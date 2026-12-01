//! Which keys of a token are the word: its literal head, the signs off its end, the parts a sign joins.

use super::decide::WordOptions;
use super::logging::technical_event;
use super::*;
use crate::constants::{JOINED_HEAD_KEPT_GROUP, JOINED_HEAD_UNASKED_ACTION, MANUAL_LAYOUT_KEPT_REASON};
use ks_context::context_action_features::digit_dot_question;
use ks_context::context_policy::ends_with_typed;
use ks_lang::boundary_model::MAX_SUFFIX;
use ks_lang::detector::DecideOptions as DetectorOptions;
use ks_lang::intent_model::CorrectionTrigger;
use ks_lang::short_words::is_short_word_override;

/// How many words of `model` longer than `start` begin with it. The lexicon is sorted: they stand between the first
/// string after `start` and the last one that begins with it.
fn words_begun_with(model: &LanguageModel, start: &str) -> usize {
    let words = model.frequencies.words();
    words.lower_bound(&format!("{start}{}", char::MAX)).saturating_sub(words.lower_bound(&format!("{start}\0")))
}

/// How the parts before the last joining sign of a token are taken when the part after it is asked alone
/// (`split_at_last_join`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum HeadParts {
    /// Pause converts the part after the sign with nothing asked about the head: the token as typed is no identifier
    /// (`is_protected_token`) and each part before the sign is settled as typed (`head_segment_settled`).
    Settled,
    /// The model is asked about the part after the sign (`joined_head`), and about the head alone when it converts the
    /// whole token: the guard judges the token with the case of its letters left to its parts (`joined_token_guarded`),
    /// and a part the lexicon cannot judge is left to the model (`head_segment_settled` of a joined part).
    Asked,
}

/// The table of prose counts of the language a layout types, by the layout's name; None for a layout with no prose.
pub(super) fn prose_of(layout: &str) -> Option<&'static str> {
    match layout {
        "us" => Some("english"),
        "ru" => Some("russian"),
        _ => None,
    }
}

impl EngineCore {
    // Resolve a key that is punctuation here but a letter in another layout.
    //
    // If the word accumulated before this key is already recognisable, the
    // key is punctuation and can safely trigger a correction. Otherwise it is
    // retained as a physical stroke (for example `,fpf` -> `база`).
    pub fn ambiguous_key_is_boundary(&mut self, event: &KeyEvent) -> EngineResult<bool> {
        if self.boundary_model.is_some() {
            // No completed-word classifier gets to cut an unfinished prefix.
            // Retain the key until a hard boundary or an idle evaluation.
            return Ok(false);
        }
        if self.strokes.is_empty() || self.source_group < 0 {
            return Ok(false);
        }
        if event.character == "'" || event.character == "-" {
            return Ok(false);
        }
        if self.strokes.iter().any(|stroke| !pystr::isalpha(&stroke.character) && Self::is_layout_letter(stroke)) {
            return Ok(false);
        }
        let strokes = self.strokes.clone();
        let source_group = self.source_group;
        let original = text_for_group(&strokes, source_group);
        let alternatives = self.alternatives_of(&strokes, source_group);
        let application = self.backend.active_application();
        let decision = self.decide_word(&original, &alternatives, source_group, &application, CorrectionTrigger::BoundaryProbe, WordOptions::default())?;
        let mut effective_length = pystr::len(&LanguageModel::normalize(&original));
        for (_, value) in &alternatives {
            effective_length = effective_length.max(pystr::len(&LanguageModel::normalize(value)));
        }
        let protected_boundary = self.flag("detection.protect_code", true) && self.detector.is_protected_token(&original);
        let key = LanguageDetector::token_key(&original);
        let ignored_boundary = self.words_setting("exclusions.words").iter().any(|word| LanguageDetector::token_key(word) == key);
        let natural_source_boundary = effective_length >= NATURAL_SOURCE_BOUNDARY_MIN_CHARACTERS
            && decision.source_score.ngram_score >= NATURAL_SOURCE_BOUNDARY_NGRAM_FLOOR;
        // A one- or two-letter word from the trusted list is recognisable, but
        // it is just as often the start of a longer word whose next letter
        // sits on this key: `j,ob[` is "общих", not "о" and a comma.
        let recognisable = decision.should_convert && !is_short_word_override(&decision);
        Ok(recognisable
            || protected_boundary
            || ignored_boundary
            || (decision.source_score.known && effective_length.to::<i64>() >= self.minimum_word_length())
            || natural_source_boundary)
    }

    /// How many of the last `tail` keys are signs, when the other layout spells a known word with the rest and the keys
    /// before the signs spell none here: `nehybhf[` is `турнирах` and no sign, `Ljk.?` is `Долю` and a question mark.
    #[must_use]
    pub fn signs_after_known_word(&self, strokes: &[Stroke], tail: usize, source_group: i64, target: i64) -> Option<usize> {
        let stem = LanguageModel::normalize(&text_for_group(&strokes[..strokes.len() - tail], source_group));
        if self.model(source_group).frequencies.contains(&stem) {
            return None;
        }
        (0..=tail).find(|signs| {
            let word = text_for_group(&strokes[..strokes.len() - signs], target);
            pystr::isalpha(&word)
                && pystr::len(&word) >= WHOLE_TOKEN_WORD_MIN_LETTERS
                && self.model(target).frequencies.contains(&pystr::casefold(&word))
        })
    }

    /// The word's keys, the signs split off its end, whether its segmentation is certain, and
    /// whether the boundary model, asked, could not split it (it abstained).
    pub fn completed_word(&mut self, strokes: &[Stroke], source_group: i64) -> (Strokes, Strokes, bool, bool) {
        let whole = || strokes.to_vec();
        let Some(model) = self.boundary_model.clone().filter(|_| self.in_models(source_group)) else {
            return (whole(), Vec::new(), true, false);
        };
        let mut tail = 0;
        for stroke in strokes.iter().rev() {
            if pystr::isalpha(&stroke.character) || !Self::is_layout_letter(stroke) {
                break;
            }
            tail += 1;
        }
        if tail == 0 {
            return (whole(), Vec::new(), true, false);
        }
        let targets = self.other_groups(source_group);
        if tail >= strokes.len() || tail.to::<i64>() > MAX_SUFFIX || targets.is_empty() {
            technical_event!(
                self.shared, "boundary_guard", "model_version": model.version,
                "reason": if tail >= strokes.len() { "no_word" } else if tail.to::<i64>() > MAX_SUFFIX { "suffix_too_long" } else { "no_target" },
                "observed_characters": strokes.len(), "ambiguous_tail": tail,
            );
            return (whole(), Vec::new(), false, false);
        }
        let original = text_for_group(strokes, source_group);
        if self.forced_target_group(source_group, &original).is_some() {
            return (whole(), Vec::new(), true, false); // Explicit full-token rule outranks segmentation.
        }
        // Segmentation cannot turn an excluded token/path into an eligible word. A word with Shift held one letter too
        // long is guarded as it will stand once its case is fixed (`guarded_text`).
        let folded = pystr::casefold(&original);
        let rejected = self.rejected_targets(source_group, &original);
        if (self.flag("detection.protect_code", true) && self.detector.is_protected_token(&self.guarded_text(strokes, tail, source_group)))
            || self.words_setting("exclusions.words").iter().any(|word| pystr::casefold(word) == folded)
            || targets.iter().all(|target| rejected.contains(target))
        {
            return (whole(), Vec::new(), false, false);
        }
        let target = targets[0];
        let alternative = text_for_group(strokes, target);
        let candidates: Vec<_> = (0..=tail.to::<i64>())
            .map(|length| model.extract(&original, &alternative, length, self.model(source_group), self.model(target)))
            .collect();
        let prediction = model.predict(&candidates).expect("at least one candidate");
        let length = prediction.suffix_length;
        technical_event!(
            self.shared, "boundary_decision", "model_version": prediction.version,
            "action": match length { None => "abstain", Some(0) => "word", Some(_) => "literal" },
            "score": logged(prediction.probability), "preserved_characters": length,
            "candidates": tail + 1, "observed_characters": strokes.len(),
        );
        match length {
            // The model could not tell a letter on a sign's key from a sign: a dictionary can.
            None => match self.signs_after_known_word(strokes, tail, source_group, target) {
                Some(signs) => (strokes[..strokes.len() - signs].to_vec(), strokes[strokes.len() - signs..].to_vec(), true, false),
                None => (whole(), Vec::new(), false, true),
            },
            Some(0) => (whole(), Vec::new(), true, false),
            Some(length) => (strokes[..strokes.len() - length].to_vec(), strokes[strokes.len() - length..].to_vec(), true, false),
        }
    }

    /// Count leading strokes up to the last ``/`` that stay literal.
    ///
    /// A slash is punctuation in both layouts, so ``bild/c,jhrb`` or a chat
    /// ``/c,jhrb`` would hide the wrong-layout ``сборки`` behind the code
    /// guard. Only the word after the last slash is analysed, and only when
    /// the contextual policy can weigh the surrounding text: the legacy
    /// detector alone keeps treating the whole token as code. The head is
    /// never replaced. A head that itself looks like a wrong-layout word
    /// abstains: one span cannot fix two words, and manual Pause still
    /// converts the whole token.
    pub fn literal_head(&self, strokes: &[Stroke], source_group: i64) -> usize {
        if !self.in_models(source_group)
            || !self.flag("detection.protect_code", true)
            || !self.flag("detection.context_aware", true)
            || !self.context_assists()
            || self.context_policy.model.is_none()
        {
            return 0;
        }
        let last_slash = strokes.iter().rposition(|stroke| stroke.character == "/");
        let targets = self.other_groups(source_group);
        let head = last_slash.map_or(0, |index| index + 1);
        let core = &strokes[head..];
        if last_slash.is_none()
            || targets.is_empty()
            || core.is_empty()
            || !self.detector.is_protected_token(&text_for_group(strokes, source_group))
            || self.detector.is_protected_token(&text_for_group(core, source_group))
            || !core.iter().all(|stroke| {
                pystr::isalpha(&stroke.character) || Self::is_layout_letter(stroke) || WORD_JOINERS.contains(&stroke.character.as_str())
            })
        {
            return 0;
        }
        let mut segment: Strokes = Vec::new();
        for stroke in &strokes[..head] {
            if stroke.character != "/" {
                segment.push(stroke.clone());
            } else if !segment.is_empty() && !self.head_segment_settled(&segment, source_group, targets[0], false) {
                return 0;
            } else {
                segment = Vec::new();
            }
        }
        head
    }

    /// Count the strokes up to the last joining sign that stay as typed while the part after it is asked alone.
    ///
    /// A hyphen joins an English term and a Russian word in Russian prose (`mongo-сервиса`,
    /// `docker-образ`), and the layout the term was typed in often types the word after it:
    /// `mongo-cthdbcf`, `lid-ht;bvt`, `multidevice-htitybz[` stayed in field logs, since
    /// the token was judged whole and its whole other reading (`ьщтпщ-сервиса`) is no word
    /// either. Asked alone, behind the head as typed, the part after the hyphen is decided as
    /// any word (19 of 20 authored terms and Russian words, 13.10.2026). Any sign typed the same
    /// in both layouts joins parts the same way (_`joins_parts`); a slash has its own rule
    /// (`literal_head`). A token the code guard protects stays whole, as before: an identifier, an
    /// assignment or an address (`user_name`, `foo=bar`, `user@host`) is not prose whose words were
    /// typed in two layouts (`joined_token_guarded`). As after a slash, the head is never replaced, a head
    /// segment that itself looks like a word in the wrong layout abstains (one span cannot fix two words;
    /// `HeadParts::Asked` says which do), and only the contextual model is asked.
    pub fn joined_head(&self, strokes: &[Stroke], source_group: i64) -> usize {
        if !self.context_asks_parts() {
            return 0;
        }
        self.split_at_last_join(strokes, source_group, HeadParts::Asked)
    }

    /// Whether the contextual model is there to ask about the parts of a token.
    fn context_asks_parts(&self) -> bool {
        self.flag("detection.context_aware", true) && self.context_assists() && self.context_policy.model.is_some()
    }

    /// The strokes up to the last joining sign, when the token is parts joined by it and every part before
    /// it is settled as typed; 0 otherwise. Pause converts the part after them alone, whatever
    /// decides automatic corrections (`schedule_manual_conversion`).
    pub fn joined_split(&self, strokes: &[Stroke], source_group: i64) -> usize {
        self.split_at_last_join(strokes, source_group, HeadParts::Settled)
    }

    /// `joined_split`, with the parts before the last joining sign taken as `parts` says.
    fn split_at_last_join(&self, strokes: &[Stroke], source_group: i64, parts: HeadParts) -> usize {
        let last_join = strokes.iter().rposition(|stroke| Self::joins_parts(stroke));
        let targets = self.other_groups(source_group);
        let Some(last_join) = last_join else {
            return 0;
        };
        let token = text_for_group(strokes, source_group);
        let guarded = if parts == HeadParts::Settled { self.detector.is_protected_token(&token) } else { self.joined_token_guarded(&token) };
        if !self.in_models(source_group) || targets.is_empty() || guarded {
            return 0;
        }
        let head = last_join + 1;
        let tail = &strokes[head..];
        if tail.len() < JOINED_PART_MIN_LETTERS || !tail.iter().all(|stroke| pystr::isalpha(&stroke.character) || Self::is_layout_letter(stroke)) {
            return 0;
        }
        let mut segment: Strokes = Vec::new();
        let mut lettered = false;
        for stroke in &strokes[..head] {
            if !Self::joins_parts(stroke) {
                segment.push(stroke.clone());
            } else if !segment.is_empty() {
                // Signs in a row (`C++-`) join as one; each run of letters must be settled as typed.
                if !self.head_segment_settled(&segment, source_group, targets[0], parts == HeadParts::Asked) {
                    return 0;
                }
                lettered = true;
                segment = Vec::new();
            }
        }
        if lettered { head } else { 0 }
    }

    /// Whether the code guard keeps a token of parts joined by a sign whole: an identifier, an assignment or an address
    /// (`user_name`, `foo=bar`, `user@host`). The case of its letters is not the token's unless all of them are capitals:
    /// a capital belongs to the part it is in, and each part is judged on its own (`head_segment_settled`; the part after
    /// the sign as any word). Judged whole, the capitals of an abbreviation or a name before the sign looked like an
    /// identifier's (`POST-pfghjc`, `HR-lbhtrnjh`, `GitHub-htgjpbnjhbq`), and the part after the sign was never asked
    /// about. A token all in capitals is guarded as typed, as before: `MONGO-CTHDBCF` stays whole.
    fn joined_token_guarded(&self, token: &str) -> bool {
        self.detector.is_protected_token(&if pystr::isupper(token) { token.to_owned() } else { pystr::casefold(token) })
    }

    /// Whether the code guard keeps the part before the sign of a token the model kept whole from being asked about
    /// alone (`decide_joined_head`). A token typed in the Russian layout is guarded with the case of its letters left to
    /// its parts (`joined_token_guarded`): its capitals are an abbreviation's or a name's (`ЕСЗ-сервер`,
    /// `ПшеРги-репозиторий`). One typed in the English layout is guarded as typed, as before: a name of two capitalised
    /// English parts is right as it stands, and its head, asked about alone, has a Russian reading the model may take
    /// (`Vue-Router` became `Мгу-Router`). The part after the sign of such a token is still asked about (`joined_head`).
    fn joined_head_guarded(&self, token: &str, source_group: i64) -> bool {
        if source_group == JOINED_HEAD_KEPT_GROUP { self.detector.is_protected_token(token) } else { self.joined_token_guarded(token) }
    }

    /// The part after the last joining sign asked as a word of its own (`joined_head`).
    ///
    /// Returns the head's length and the part's decision when the model converts the part and the
    /// head stays: a token kept whole (`mongo-cthdbcf`), or one converted whole although the model,
    /// asked about the head alone, keeps it (`docker-j,hfp` became `вщслук-образ`; `docker` alone is
    /// kept at p=1.0, while `BB` of `BB-fccbcntyn` is only a suggestion and the whole `ИИ-ассистент`
    /// stands). Signs split off the end (`replayed_signs`) stay split off the part: `mongo-cthdbcf/` is
    /// `mongo-сервиса.`. Otherwise the token stays as the whole of it was judged, with that
    /// judgement's context result.
    pub fn decide_joined_part(
        &mut self, strokes: &[Stroke], signs: &[Stroke], source_group: i64, targets: &[i64], application: &str, trigger: CorrectionTrigger,
        boundary: Option<&Stroke>, whole: &DetectionDecision,
    ) -> EngineResult<Option<(usize, DetectionDecision)>> {
        let split = self.joined_head(strokes, source_group);
        if split == 0 {
            return Ok(None);
        }
        let head = &strokes[..split - 1];
        let tail = &strokes[split..];
        let original = text_for_group(tail, source_group);
        let alternatives: Alternatives = targets.iter().map(|group| (*group, text_for_group(tail, *group))).collect();
        if trigger == CorrectionTrigger::Pause
            && signs.is_empty()
            && self.word_begun(&original, source_group, &alternatives[0].1, targets[0], application)?
        {
            // A pause in the middle of the part is a pause to think, as in the middle of a word.
            return Ok(None);
        }
        let result = self.context_result.clone();
        let baseline = self.last_baseline.clone();
        let closing: Strokes = signs.iter().chain(boundary).cloned().collect();
        let following: Alternatives = targets.iter().map(|group| (*group, text_for_group(&closing, *group))).collect();
        let decision = self.decide_word(&original, &alternatives, source_group, application, trigger, WordOptions {
            literal_tail: signs.iter().map(|stroke| stroke.character.as_str()).collect(),
            boundary_text: boundary.map_or_else(String::new, |boundary| boundary.character.clone()),
            following: Some(following),
            ..WordOptions::default()
        })?;
        let parted = self.context_result.clone();
        let parted_baseline = self.last_baseline.clone();
        let mut head_action: Option<&'static str> = None;
        if decision.should_convert && whole.should_convert && source_group != JOINED_HEAD_KEPT_GROUP {
            // The model converts the whole token, and only a head typed in the English layout may override it.
            head_action = Some(JOINED_HEAD_UNASKED_ACTION);
        } else if decision.should_convert && whole.should_convert {
            let head_alternatives: Alternatives = targets.iter().map(|group| (*group, text_for_group(head, *group))).collect();
            let head_text = text_for_group(head, source_group);
            let joiner = strokes[split - 1].character.clone();
            // The head is asked with the caret right after it, in the field its part was decided in. Read again, the
            // field shows the whole token, not the head, and the read was refused as a changed field: the head had no
            // answer and the whole token converted, `proxy-ghbkj;tybt` became `зкщчн-приложение` (the owner's
            // typing, 09.11.2026).
            let field_override = parted.as_ref().and_then(|asked| asked.field.as_ref()).map(|field| {
                let typed = format!("{head_text}{joiner}");
                let before = if ends_with_typed(&field.before, &typed) {
                    pystr::slice(&field.before, None, Some(-pystr::len(&typed).to::<i64>())).to_owned()
                } else {
                    String::new()
                };
                field_with(field, before, String::new())
            });
            self.decide_word(&head_text, &head_alternatives, source_group, application, CorrectionTrigger::Punctuation, WordOptions {
                boundary_text: joiner,
                field_override,
                ..WordOptions::default()
            })?;
            head_action = Some(
                self.context_result.as_ref().and_then(|asked| asked.prediction.as_ref()).map_or("none", |prediction| prediction.action.as_str()),
            );
        }
        let taken = decision.should_convert && matches!(head_action, None | Some("keep"));
        technical_event!(
            self.shared, "joined_part_decision", "trigger": trigger.as_str(), "head_characters": split, "part_characters": tail.len(),
            "signs": signs.len(), "whole_converted": whole.should_convert, "part_converted": decision.should_convert,
            "head_action": head_action, "taken": taken,
        );
        if !taken {
            self.context_result = result;
            self.last_baseline = baseline;
            return Ok(None);
        }
        self.context_result = parted;
        self.last_baseline = parted_baseline;
        Ok(Some((split, decision)))
    }

    /// The part before a joining sign converted alone, the part after it kept as typed.
    ///
    /// An English term typed in the Russian layout before a Russian word is no word whole: `зкщ-тарифу` is `pro-тарифу`,
    /// its whole other reading `pro-nfhbae` is no word either, and the model kept the token (p=0.986), while `зкщ` before
    /// a space became `pro`. When the part after the sign is a word of its language as typed (`word_of_its_language`:
    /// the lexicon holds no `репозиторий`, which Russian prose uses, and `ПшеРги-репозиторий` stayed for
    /// `GitHub-репозиторий`) and settled so (`head_segment_settled`, and not `сервисаююю`, `сервиса...` typed in the
    /// Russian layout), and its other reading is no word of the other language (the guard settles an abbreviation as
    /// typed, and `ВО` of `зкщ-ВО`, `pro-DJ` typed all in the Russian layout, reads `DJ`), the model is asked about the
    /// part before the last sign alone, in the field before the token, with the sign as its boundary: the lexicons do not
    /// know most terms (`ыущ`, the model's `seo`). A part before the sign that is a word of its own lexicon while its other
    /// reading is none (`по` of `по-разному`) is not asked about. Converted, the part is typed in the other layout, and the
    /// sign and the word after it again as they were, in the layout that stays (`kept_tail`). Only a token ended by a
    /// space, and only a part whose other reading is letters too: `экс` of `экс-чемпион` reads `'rc`, which the model
    /// converted alone.
    ///
    /// The part before the last sign may be parts joined by the same sign, a term of several words (`Цш-Аш` of
    /// `Цш-Аш-роутер` is `Wi-Fi`, `у-ьфшд` of `у-ьфшд-рассылка` is `e-mail`): each is letters whose other reading is
    /// letters, together at least `JOINED_PART_MIN_LETTERS` of them, and the model is asked about them as one, as the term
    /// is written. Such a head is not asked about when every part of it is a word of its own lexicon whose other reading
    /// is none (`Ростов-на` of `Ростов-на-Дону`), as a head of one part is not.
    ///
    /// The caller asks about a token kept whole and about one the model converted whole (`whole_converted`), typed in a
    /// layout of the language models (`commit_word`). The model converted `Цш-Аш-роутер` whole, to `Wi-Fi-hjenth`
    /// (p=0.995), though `роутер` is a word typed right: when the model, asked about the part before the last sign alone,
    /// converts it, that part converts alone instead. Otherwise the whole conversion stands.
    pub fn decide_joined_head(
        &mut self, strokes: &[Stroke], boundary: &Stroke, source_group: i64, target: i64, application: &str, whole_converted: bool,
    ) -> EngineResult<Option<PlanRef>> {
        let joins: Vec<usize> = strokes.iter().enumerate().filter(|(_, stroke)| Self::joins_parts(stroke)).map(|(index, _)| index).collect();
        let Some(&join) = joins.last() else {
            return Ok(None);
        };
        let (head, tail) = (&strokes[..join], &strokes[join + 1..]);
        let parts: Vec<&[Stroke]> = head.split(|stroke| Self::joins_parts(stroke)).collect();
        let letters = |part: &[Stroke]| !part.is_empty() && part.iter().all(|stroke| pystr::isalpha(&stroke.character) || Self::is_layout_letter(stroke));
        let own_word = |part: &[Stroke]| {
            self.model(source_group).score(&text_for_group(part, source_group)).known && !self.model(target).score(&text_for_group(part, target)).known
        };
        // A space is never kept back (only Enter and Tab are, `KeyDisposition::Defer`).
        if boundary.character != " "
            || joins.iter().any(|index| strokes[*index].character != strokes[join].character)
            || head.len() + 1 - joins.len() < JOINED_PART_MIN_LETTERS
            || tail.len() < JOINED_PART_MIN_LETTERS
            || !letters(tail)
            || !parts.iter().all(|part| letters(part) && pystr::isalpha(&text_for_group(part, target)))
            || !self.context_asks_parts()
            || self.joined_head_guarded(&text_for_group(strokes, source_group), source_group)
            || !self.head_segment_settled(tail, source_group, target, false)
            || !self.word_of_its_language(source_group, &text_for_group(tail, source_group))?
            || self.word_of_its_language(target, &text_for_group(tail, target))?
            || parts.iter().all(|part| own_word(part))
        {
            return Ok(None);
        }
        let head_text = text_for_group(head, source_group);
        let alternatives: Alternatives = vec![(target, text_for_group(head, target))];
        let result = self.context_result.clone();
        let baseline = self.last_baseline.clone();
        let field_override = result.as_ref().and_then(|asked| asked.field.clone());
        let boundary_text = strokes[join].character.clone();
        let decision = self.decide_word(&head_text, &alternatives, source_group, application, CorrectionTrigger::Punctuation, WordOptions {
            boundary_text,
            field_override,
            ..WordOptions::default()
        })?;
        technical_event!(
            self.shared, "joined_head_asked", "head_characters": head.len(), "head_parts": parts.len(), "part_characters": tail.len(),
            "whole_converted": whole_converted, "converted": decision.should_convert,
        );
        self.context_result = result;
        self.last_baseline = baseline;
        if !decision.should_convert {
            return Ok(None);
        }
        let kept = text_for_group(&strokes[join..], source_group);
        Ok(Some(Arc::new(CorrectionPlan {
            context_field: self.context_field_id(),
            kept_tail: strokes.len() - join,
            ..CorrectionPlan::new(
                strokes.to_vec(), Some(boundary.clone()), source_group, decision.target_group, text_for_group(strokes, source_group),
                format!("{}{kept}", decision.replacement), decision.confidence, application,
            )
        })))
    }

    /// The correction of a token an early switch began to convert while it was typed and whose part after the sign
    /// converts back at its boundary, from the layout the token was begun in.
    ///
    /// `ьщтпщ-сервиса` typed in the Russian layout: the early switch made `ьщтп` `mong` and the rest was typed in English,
    /// `o-cthdbcf`, whose part after the hyphen converts back (`mongo-сервиса`). Corrected alone, the part was all undo
    /// took back, and it left `mongo-cthdbcf`. The correction covers the whole token instead: the part before the sign in
    /// the layout the switch went to, the sign and the rest in the one it was begun in (`kept_tail`), which stays, and
    /// undo types every key back in that layout, as after the early switch of a word of one part (`typed`). Signs split
    /// off the end go with the rest (`mongo-cthdbcf/` is `mongo-сервиса.`). A boundary the converted word takes as another
    /// sign (`replay_sign_with_word`: `?` is `,`) leaves the part corrected alone, as before.
    #[expect(clippy::too_many_arguments, reason = "the token's parts, its ends and the layouts are one correction's inputs")]
    pub fn whole_token_from(
        &self, stem: &[Stroke], signs: &[Stroke], split: usize, boundary: &Stroke, opened: &[Stroke], begun_in: i64, decision: &DetectionDecision,
        application: &str,
    ) -> Option<PlanRef> {
        let current = decision.source_group;
        let probe = Arc::new(CorrectionPlan::new(Vec::new(), Some(boundary.clone()), current, begun_in, String::new(), String::new(), 0.0, application));
        if Self::replay_sign_with_word(&probe, opened).sign_replayed {
            return None;
        }
        let sign = split - 1;
        let keys: Strokes = stem.iter().chain(signs).cloned().collect();
        Some(Arc::new(CorrectionPlan {
            context_field: self.context_field_id(),
            kept_tail: keys.len() - sign,
            typed: text_for_group(&keys, begun_in),
            ..CorrectionPlan::new(
                keys.clone(), Some(boundary.clone()), begun_in, current, text_for_group(&keys, current),
                format!("{}{}", text_for_group(&keys[..sign], current), text_for_group(&keys[sign..], begun_in)), decision.confidence, application,
            )
        }))
    }

    /// The part after the last joining sign of a token typed right after the user picked its layout by hand.
    ///
    /// The pick protects the word it was made for, and a joining sign ends that word: picked English for
    /// `frontend` and gone on to `-магазин` without switching back, the user typed `frontend-vfufpby`, and the
    /// whole token stayed as a protected word (09.11.2026). The head stays as typed, whatever the model says of
    /// it; the part after the sign is asked as any word (`decide_joined_part`, with the whole kept).
    pub fn protected_joined_part(
        &mut self, strokes: &[Stroke], signs: &[Stroke], source_group: i64, targets: &[i64], application: &str, trigger: CorrectionTrigger,
        boundary: &Stroke,
    ) -> EngineResult<Option<(usize, DetectionDecision)>> {
        let original = text_for_group(strokes, source_group);
        let score = self.model(source_group).score(&original);
        let kept = DetectionDecision::new(false, &original, &original, source_group, source_group, 0.0, MANUAL_LAYOUT_KEPT_REASON, score.clone(), score);
        self.decide_joined_part(strokes, signs, source_group, targets, application, trigger, Some(boundary), &kept)
    }

    /// A head segment is settled when nothing suggests it needs conversion.
    ///
    /// A segment whose other reading is a word of its lexicon is not, unless it is a part before a joining sign that the
    /// model is asked about (`joined_part`, `HeadParts::Asked`) and the lexicon cannot judge: a word of its own lexicon
    /// too, whose two readings the detector weighs as it weighs a segment whose other reading is no word, or a part of
    /// fewer letters than `JOINED_PART_MIN_LETTERS`, which tells nothing of its layout. `key` of `key-afqk` reads `лун`,
    /// a Russian word, and `C` of `USB-C-rf,tkm` reads the Russian `С`: both tokens converted whole (`лун-файл`,
    /// `ГЫИ-С-кабель`) with no question about the part after the sign. Such a head stays only by the model
    /// (`decide_joined_part`): a token the model converts whole is converted whole unless the model, asked about the head
    /// alone, keeps it (and only a head typed in the English layout is asked), and a token it keeps whole was judged with
    /// its head.
    fn head_segment_settled(&self, segment: &[Stroke], source_group: i64, target: i64, joined_part: bool) -> bool {
        let original = text_for_group(segment, source_group);
        if self.detector.is_protected_token(&original) || (joined_part && segment.len() < JOINED_PART_MIN_LETTERS) {
            return true;
        }
        let alternative = text_for_group(segment, target);
        if self.model(target).score(&alternative).known && !(joined_part && self.model(source_group).score(&original).known) {
            return false;
        }
        let alternatives = [(target, alternative)];
        let decision = self.detector.decide(&original, &alternatives, source_group, &DetectorOptions {
            minimum_length: 1,
            confidence_threshold: self.confidence_threshold(),
            aggressive: self.flag("detection.aggressive", false),
            protect_code: true,
            use_intent_model: self.flag("detection.intent_model_enabled", true),
            ..DetectorOptions::default()
        });
        decision.is_ok_and(|decision| !decision.should_convert)
    }

    /// Keys at the end of a token that are signs in the other layout, when the token is no word.
    ///
    /// `hello,` typed in the Russian layout is `руддщб`: the comma is the key of `б`. And
    /// `текст.` typed in the English layout is `ntrcn/`: the period is the key of `/`, a
    /// sign in both layouts but another one. The word is judged without them and, if it
    /// converts, they are replayed with it; a token that is a word as typed (`хлеб`) keeps
    /// its letters, and a key that types the same sign in both layouts is no part of this.
    pub fn replayed_signs(&self, strokes: &[Stroke], source_group: i64) -> usize {
        let targets = self.other_groups(source_group);
        let Some(&target) = targets.first() else {
            return 0;
        };
        let target = target.to::<i32>();
        let mut count = 0;
        for stroke in strokes.iter().rev() {
            let meant = stroke.character_for(target);
            if meant.is_empty() || pystr::isalpha(meant) || pystr::isspace(meant) || meant == stroke.character {
                break;
            }
            count += 1;
        }
        if count == 0
            || strokes.len() - count < REPLAYED_SIGNS_MIN_STEM_LETTERS
            || strokes[..strokes.len() - count]
                .iter()
                .any(|stroke| !(pystr::isalpha(&stroke.character) || pystr::isalpha(stroke.character_for(target)) || Self::joins_parts(stroke)))
            || self.model(source_group).score(&text_for_group(strokes, source_group)).known
        {
            // A token with digits or other signs inside (`з+1ю` for `p+1.`) is judged whole, as before,
            // and so is one whose rest is a single letter: `чё` is not `ч` with a backtick. A key that is
            // a letter in the other layout is a letter of the word: `Ct,z/` is `Себя.`; a sign typed the
            // same in both layouts joins its parts (joins_parts): `mongo-cthdbcf/` is `mongo-сервиса.`.
            return 0;
        }
        count
    }

    pub fn with_signs(&self, plan: &PlanRef, signs: &[Stroke]) -> PlanRef {
        if signs.is_empty() {
            return plan.clone();
        }
        plan.replaced_with(|plan| {
            plan.strokes.extend(signs.iter().cloned());
            plan.original.push_str(&text_for_group(signs, plan.source_group));
            plan.replacement.push_str(&text_for_group(signs, plan.target_group));
        })
    }

    /// Replay a sign typed right after a converted word in the new layout too.
    ///
    /// A person typing Russian in the English layout presses the keys of the Russian
    /// layout for signs as well: the comma is Shift+/, so `ghbdtn?` is `привет,`, and
    /// `ltkf&` is `дела?`; `support@mail.ru` typed in the Russian layout has `"` where
    /// `@` was meant. A key that is a sign in both layouts but a different one was
    /// pressed for the layout the word was meant in - unless it is a quotation mark and
    /// one opened the word (`opened`): then it closes the quotation, and `"john"` keeps
    /// both quotes.
    #[must_use]
    pub fn replay_sign_with_word(plan: &PlanRef, opened: &[Stroke]) -> PlanRef {
        let Some(boundary) = plan.boundary.clone() else {
            return plan.clone();
        };
        if boundary.deferred
            || !plan.trailing.is_empty()
            || !plan.head.is_empty()
            || pystr::isspace(&boundary.character)
            || (boundary.character == "\"" && opened.iter().any(|stroke| stroke.character == "\""))
        {
            return plan.clone();
        }
        let meant = boundary.character_for(plan.target_group.to::<i32>());
        if meant.is_empty() || meant == boundary.character || pystr::isalpha(meant) || pystr::isspace(meant) {
            return plan.clone();
        }
        let meant = meant.to_owned();
        plan.replaced_with(|plan| {
            plan.strokes.push(boundary.clone());
            plan.boundary = None;
            plan.sign_replayed = true;
            plan.original.push_str(&boundary.character);
            plan.replacement.push_str(&meant);
        })
    }

    pub fn plan_from_decision(
        &self, strokes: &[Stroke], boundary: Option<&Stroke>, application: &str, decision: &DetectionDecision, mode: &'static str,
    ) -> PlanRef {
        if mode == "boundary"
            && boundary.is_some_and(|boundary| pystr::isspace(&boundary.character) && !boundary.deferred)
            && digit_dot_question(&decision.original, &decision.replacement, "space")
        {
            // Digits with the Russian letter on the key of the English dot (`2ю` for `2.`): the person writes
            // Russian and pressed the English key for the sign, so the layout stays where it is (target_group is the
            // source one) and the keys are typed again in the other layout as literals: Windows types each by the key of
            // the current layout that has its character, and otherwise the backends type them in their own layout before
            // restoring the current one, as the "@" of a mention (execute_correction). Retyped in the English layout as a
            // conversion, the next Russian word would come out in Latin letters.
            return Arc::new(CorrectionPlan {
                mode: "sign",
                context_field: self.context_field_id(),
                ..CorrectionPlan::new(
                    strokes.to_vec(), boundary.cloned(), decision.source_group, decision.source_group, decision.original.clone(),
                    decision.replacement.clone(), decision.confidence, application,
                )
            });
        }
        Arc::new(CorrectionPlan {
            mode,
            context_field: self.context_field_id(),
            ..CorrectionPlan::new(
                strokes.to_vec(), boundary.cloned(), decision.source_group, decision.target_group, decision.original.clone(),
                decision.replacement.clone(), decision.confidence, application,
            )
        })
    }

    pub fn context_field_id(&self) -> String {
        self.context_result
            .as_ref()
            .and_then(|result| result.field.as_ref())
            .filter(|field| field.source != "observed")
            .map_or_else(String::new, |field| field.field_id.clone())
    }

    /// The start of a word still being typed: `PAUSE_WORD_START_LETTERS` to `PAUSE_WORD_START_MAX_LETTERS` letters that
    /// many words of their own language begin with, or few words that its prose is full of (`ес` for `есть` and `если`),
    /// the letters being no word themselves. A pause after them is a pause to think, and the word is decided at
    /// its boundary: after a word left in the same layout, whatever the letters read in the other one; with none before
    /// them, when they are two whose other reading is no word of the other language's prose. `иг` is the start of `игру`
    /// and `bu` no English word, while `ша` typed for `if` is.
    ///
    /// After a word, the letters used to be judged at the pause when their other reading was a word of prose: `ин` became
    /// `by` in the middle of `инструкция`, `уд` became `el`, `рез` became `htp`, and the layout changed under the rest of
    /// the word. Of the words of a user's field batteries stopped at so, 22 were starts of the word typed on and 9 were
    /// erased and typed again (13.11.2026). Alone in a field two letters and a wait are as often a whole word: an address
    /// typed into a browser.
    pub fn word_begun(&self, original: &str, group: i64, alternative: &str, target: i64, application: &str) -> EngineResult<bool> {
        let letters = pystr::len(original);
        if !(PAUSE_WORD_START_LETTERS..=PAUSE_WORD_START_MAX_LETTERS).contains(&letters) || !pystr::isalpha(original) || !self.in_models(group) {
            return Ok(false);
        }
        let start = pystr::casefold(original);
        if words_begun_with(self.model(group), &start) < PAUSE_WORD_START_MIN_WORDS.to::<usize>() {
            // Few words begin so, and they may be among the most frequent of the language: `ес` begins `есть` and `если`.
            // Letters that are a word themselves (`что`, which begins `чтобы`) are judged at the pause as a word.
            let Some(prose) = prose_of(&self.layout_name(group)).filter(|_| !self.model(group).frequencies.contains(&start)) else {
                return Ok(false);
            };
            let table = self.term_frequency()?;
            let table = table.term(prose);
            let met = table.prefix_count_sum(&start);
            if met < PAUSE_WORD_START_PROSE_MIN_COUNT {
                return Ok(false);
            }
        }
        if self.context_for(application).1 == Some(group) {
            return Ok(true);
        }
        if letters != PAUSE_WORD_START_LETTERS {
            return Ok(false);
        }
        let Some(prose) = prose_of(&self.layout_name(target)) else {
            return Ok(false);
        };
        Ok(self.term_frequency()?.term(prose).count(&pystr::casefold(alternative)) < CONTEXT_TERM_FREQUENCY_BUCKET_BOUNDS[0].to::<u64>())
    }

    /// Whether Pause still converts the last word once `keys` follow it.
    ///
    /// Spaces and signs typed the same in every layout change nothing a conversion of the word would have to
    /// undo: they are deleted with it and typed again as they were. A user pressed Pause on `цуиоы` with a
    /// few such keys typed after it, got only the other layout, and erased and typed the word again (13.10.2026;
    /// 9 of the 16 such presses in the PC logs since 01.10 were followed by the word typed again by hand).
    /// Letters, Backspace, the arrow keys, a click, Enter and Tab end the reach as before.
    pub fn pause_reaches_past(&self, keys: &[Stroke]) -> bool {
        let Some(plan) = &self.last_committed else {
            return false;
        };
        let Some(boundary) = &plan.boundary else {
            return false;
        };
        !self.last_committed_stale
            && !is_action_boundary_key(&boundary.key_name)
            && any_alpha(&plan.original)
            && plan.trailing.len() + 1 + keys.len() <= PAUSE_TRAILING_MAX_KEYS
            && keys.iter().all(|key| {
                !is_action_boundary_key(&key.key_name)
                    && ((!key.characters.is_empty() && key.characters.iter().all(|character| character == " ") && key.character == " ")
                        || Self::joins_parts(key))
            })
    }

    /// Make `keys`, typed after the last word, part of what Pause deletes and types again (`pause_reaches_past`).
    ///
    /// They are the same in every layout, so they take the group of the word's boundary: a correction types its
    /// literal keys in one layout.
    pub fn extend_last_committed(&mut self, keys: &[Stroke]) {
        let plan = self.last_committed.clone().expect("a last committed word");
        let boundary = plan.boundary.clone().expect("with a boundary");
        let group = boundary.group;
        let extra: Strokes = keys.iter().map(|key| key_of(KeyEvent { group, ..(**key).clone() })).collect();
        self.last_committed = Some(plan.replaced_with(|plan| {
            plan.trailing.push(boundary);
            plan.trailing.extend(extra[..extra.len() - 1].iter().cloned());
            plan.boundary = extra.last().cloned();
        }));
    }

    /// The last word, if one Backspace puts the caret right after it.
    ///
    /// Only a word ended by one plain boundary character qualifies: nothing
    /// was typed or clicked since (it is not stale), no literal punctuation
    /// sits between the word and that boundary, and the boundary is not
    /// Enter or Tab, whose effect on the text one Backspace cannot undo.
    pub fn reopenable_committed_word(&self) -> Option<PlanRef> {
        let plan = self.last_committed.as_ref()?;
        let boundary = plan.boundary.as_ref()?;
        if self.last_committed_stale
            || !self.strokes.is_empty()
            || !self.symbol_strokes.is_empty()
            || !plan.trailing.is_empty()
            || plan.strokes.is_empty()
            || is_action_boundary_key(&boundary.key_name)
            || pystr::len(&boundary.character) != 1
        {
            return None;
        }
        Some(plan.clone())
    }

    /// Whether `word`, the last word, stands as a hotkey of the user's left it: converted with the conversion hotkey, or
    /// put back by undo. The keys are those very keys, not keys typed again.
    pub fn left_by_hand(&self, word: &CorrectionPlan) -> bool {
        self.last_correction
            .as_ref()
            .is_some_and(|last| !last.automatic && last.strokes.first().zip(word.strokes.first()).is_some_and(|(theirs, typed)| Arc::ptr_eq(theirs, typed)))
    }

    pub fn layout_name(&self, group: i64) -> String {
        self.settings.with_value("detection.layouts", |names| {
            let default = ["us", "ru"];
            match names {
                Some(Value::Array(items)) => usize::try_from(group).ok().and_then(|index| items.get(index)).and_then(Value::as_str).unwrap_or("").to_owned(),
                _ => usize::try_from(group).ok().and_then(|index| default.get(index)).copied().unwrap_or("").to_owned(),
            }
        })
    }

    pub fn layout_letters(&self, group: i64) -> HashSet<char> {
        let keys = match self.layout_name(group).as_str() {
            "us" => ks_text::layouts::US_KEYS,
            "ru" => ks_text::layouts::RU_KEYS,
            _ => "",
        };
        let mut letters = HashSet::new();
        for key in keys.chars().filter(|key| ks_text::ucd::isalpha(*key)) {
            letters.insert(key);
            letters.extend(pystr::upper(&key.to_string()).chars());
        }
        letters
    }

    #[must_use]
    pub fn letters_before(text: &str) -> String {
        let mut start = text.len();
        for (index, character) in text.char_indices().rev() {
            if !ks_text::ucd::isalpha(character) {
                break;
            }
            start = index;
        }
        text.get(start..).unwrap_or_default().to_owned()
    }

    #[must_use]
    pub fn letters_after(text: &str) -> String {
        let end = text.char_indices().find(|(_, character)| !ks_text::ucd::isalpha(*character)).map_or(text.len(), |(index, _)| index);
        text.get(..end).unwrap_or_default().to_owned()
    }

    #[must_use]
    pub fn reads_alike(plan: &CorrectionPlan) -> bool {
        // A token of signs that the other layout types the same (`-`, `2`): nothing in it to convert.
        plan.original == plan.replacement && !any_alpha(&plan.original)
    }

    /// Only the whole token, the sign split off its end included, reads as a word in the other layout.
    ///
    /// `t\`` is `её`, while `t` alone, `е`, is no word. When the word without the
    /// sign is a word itself, the boundary model's split stands.
    pub fn sign_reads_as_letter(&self, plan: &PlanRef) -> bool {
        let keys: Strokes = plan.strokes.iter().chain(plan.trailing.iter()).cloned().collect();
        let whole = text_for_group(&keys, plan.target_group);
        self.known_reading(plan.target_group, &whole) && !self.model(plan.target_group).score(&plan.replacement).known
    }

    /// Whether a lexicon of the group holds the text, spelt with `ё` or with `е`: Russian writes `ё` as `е` as often
    /// as not, and a lexicon may hold one spelling alone. The shipped one holds `ее` and not `её`, and `T\`` opening a
    /// sentence stayed for `Её` (the development sentences of the Tatoeba dump, 22.10.2026).
    pub fn known_reading(&self, group: i64, text: &str) -> bool {
        let model = self.model(group);
        model.score(text).known || model.score(&text.replace('ё', "е").replace('Ё', "Е")).known
    }

    /// Whether the text is a word of the group's language: the lexicon holds it (`known_reading`), or prose of that
    /// language uses it at least `KEPT_WORD_PROSE_MIN_COUNT` times (the term tables): the shipped Russian lexicon holds no
    /// `ой`, `ох` or `эх`.
    pub fn word_of_its_language(&self, group: i64, text: &str) -> EngineResult<bool> {
        let prose = if group == 1 { "russian" } else { "english" };
        Ok(self.known_reading(group, text) || self.term_frequency()?.term(prose).count(&pystr::casefold(text)) >= KEPT_WORD_PROSE_MIN_COUNT)
    }
}

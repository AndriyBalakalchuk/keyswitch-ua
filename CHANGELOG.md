# Changelog

All notable changes to KeySwitch are documented in this file.

## Unreleased

- The layout a window comes with is no longer taken for one picked by hand when KeySwitch sees it later than the move to that window. Windows and macOS keep a layout per window. When a click, a key of another program or a correction's own check told of the move and the poll or the next key then showed the window's layout, that layout was booked as the user's choice: the next word was left as typed, with the hint that the layout had been switched by hand. The first window after the start, with the program's own window in front before it (as after an update), was the same.
- For developers: `EngineCore::adopt_window_layout` reads the layout of the window the engine has just come to (`InputBackend::current_group`) where it learns of the move, in `focus_changed` and for the first window after `KeySwitchEngine::start` (`EngineCore::start_layout_unconfirmed`, which a replay session leaves unset: a replay knows no layout before its first look), and takes it as the current layout without protecting a word, as `observe_group_after` takes a layout that came with the move; the log has it as `layout_change_observed` with `"focus_changed": true` and the source of the look, `"poll"` for the poll and `"window"` for the others. A poll that notices the move itself drops the layout it read before it looked at the window, so a window that came between the two reads no longer leaves the old window's layout over the new window's. `ks-trace` answers that look, in a trace of the Python engine that never read a layout, as a layout that cannot be read: the look takes nothing there, as the Python took nothing.

## 0.77.0 — 2026-12-02

- KeySwitch keeps less in memory and answers a key faster, with every decision as before. On Windows the program holds 18.8 MiB a minute after its start instead of 35.7 MiB, and peaks at about 51 MiB while it starts instead of about 94 MiB (committed memory, Windows 11 in a virtual machine, the builds of CI, three starts each a minute long). The Windows installer is 0.2 % larger (32 KB), with the code that reads the packed tables. On Linux the whole process, started as installed with its Hunspell dictionaries, holds 87 MiB a minute after its start instead of 108 MiB, 48.5 MiB of memory of its own instead of 69 MiB, and peaks at about 112 MiB while it starts instead of about 149 MiB (Xvfb; three starts of each a minute long, eight to the peak). The engine, as Windows and macOS build it without Hunspell, keeps 15.5 MiB of models instead of 32.4 MiB, is built in 0.38 s instead of 0.51 s with 9 % less processor time, and takes 45 µs a key on average instead of 77 µs over 800 typed rows (the 99th percentile 0.27 ms instead of 0.75 ms), with the same 799 rows ending as meant.
- A comma, a full stop or another sign pressed with the space, the space down before the sign's key comes up, no longer cancels the typo correction or the fix of two capitals the sign made: `привте, ` becomes `привет, ` and `ПРивет. ` becomes `Привет. `, as a layout correction at a sign already did, and the undo hotkey puts back the word as typed with its sign and space.
- A field that shows the reader only its input buffer (VS Code without its screen reader mode, or a browser field read before it caught up with the keys) is read once a word: the keys the engine saw stand for the rest of the word, as they did for that letter, and the next word reads the field again. Before, the early switch read such a field again at every later letter of the word, and found no more in it.
- For developers: the tables of the language, orthotactic, intent and context models are kept front-coded (`CompactWords`: sorted blocks of 32 names, Cyrillic in a one-byte alphabet) with their values packed (`CompactCounts`, a four-weight row in a one-byte tag and two to four bytes a weight, bit-packed typo forms), and the context model's clones share one `WeightTable`. The features of a word are gathered in one reusable arena of each thread (`FeatureArena`), whose hash takes the low 32 bits so that a 32-bit build spreads names over its slots as a 64-bit one does. The term tables are sorted by their first sixteen bytes before their names are compared, the orthotactic model is parsed from the file's bytes as before, and the other large tables are parsed as a stream; the lexicon supplement is checked to be UTF-8 throughout, as `json.loads` of its bytes did. A prefix model artifact may name the index it was trained on (`prefix_lexicon`: `plain` or `held`), which the engine and the replay give it. `ks-train` shares one context model across its workers, and `kernel::predict` runs in chunks with the same result to the bit. Every report and model the trees reproduce is byte for byte as before: the engine's reports, the seals of the boundary, orthotactic and intent models, the retired families, the typo evaluation, and the replay of a user's field batteries with Hunspell and without.
- For developers: `field-gate` replays the batteries itself, in one process with the models loaded once (`ks_replay::runner::replay_batteries`), each battery from a fork of its own with a folder of its own, so a rule one battery teaches the engine (`learning.json`) does not reach the next battery of the same worker and the answer does not depend on `--jobs`; `--replay <ks-replay>` still runs a process a battery. Over the batteries the release is checked with, every report is byte for byte the report of a process a battery, with `--jobs` 4 and 1, with Hunspell and without; with `--jobs 4` and without Hunspell the gate takes 9 s and 35 s of the processor instead of 16 s and 88 s with a process a battery. Scenes: `battery_forks.rs`, `sign_rollover.rs`, `settings_after_engine.rs` and the lagging field of `early_field.rs` in `crates/ks-replay/tests`.

## 0.76.1 — 2026-11-29

- Windows: corrections in Notepad of Windows 11 are lost or garbled far less often. A word converted at its space or sign often came out in part or not at all (`нежный.` alone was right in 17 of 40 tries); a word converted while it was typed after another word came out as its last letter repeated (`привет hello` as `привет llllo`); a sign kept after a converted word came out wrong (`rfr,` as `rfrб`); and a capital a correction typed again came out small (`Железных` as `железных`). A correction now erases the old text and types the new one in one go, once the layout has changed; a word converted while it is typed is typed as keys again, as in 0.75.1; a sign the layout in use has on some key is typed by that key, so `пункт 2ю` becomes `пункт 2.` without switching the layout back and forth; and in Notepad, whose spell check reads Shift only when it gets to a key, one key of a correction that needs Shift is typed as its character, a sign before a capital. In Notepad of a Windows 11 virtual machine `нежный.` came out right in 40 of 40 tries, 120 rows of such shapes in 108 against 46 with 0.76.0, and 90 rows of signs and capitals in 56 against 34; in Edge, VS Code and Windows Terminal 120 of 120 rows stay right
- For developers: `Inner::inject_correction_inner` sends a correction's Backspaces in the call of the keys they make room for, once the new layout has settled (`WINDOWS_LAYOUT_SETTLE_SECONDS`) and the place of typing has been looked at again. The character path of 0.76.0 is gone: `unicode_replacement`, `no_user_key_on_its_way`, `send_layout_free`, `UNICODE_CORRECTION_MAX_EVENTS` and `Injection::verified_in_field`. Literal keys (`Injection::trailing`, a kept boundary) whose character the target layout types on another key go by that key with the rest (`literal_keys`, `key_in_layout`, `WindowsAPI::key_for_character` on `VkKeyScanExW` and `MapVirtualKeyExW`): only while the window has the pair's own layout for the target, for a key that needs no modifier but Shift, and when `ToUnicodeEx` under the present Caps Lock gives that very character. Otherwise they go in their own layout as before; then the Backspaces of a plan that converts no key wait for them and go in their call, the keys after them wait `WINDOWS_LAYOUT_SETTLE_SECONDS` once the layout is back, and a click in the pause asks the layout back without waiting for it. In a field of `SLOW_INPUT_FIELD_CLASSES` one key of the correction whose character depends on Shift (`shifted_for`, or the user holding Shift) goes as `KEYEVENTF_UNICODE` in its place and in the same call (`one_as_character`, `character_inputs`), a sign before a letter, and only one: with its spell check on, that field takes several such characters of one call all as the last one. The keys the user typed stay keys
- For developers: `WindowsBackend::answer_native` answers KeySwitch's own keys (`NativeKeyEvent::injected`, the extra info `KEYSWITCH_EXTRA_INFO`) before anything else: it keeps only the books of the keys down (`track_key_state`; not for the mask key of `mask_menu` and not for a character typed as such) and passes them, with no window, layout or translation asked and nothing sent to the listener, whose `enqueue` dropped them all. `consumes` and the event built further on no longer meet them. Measured with a watching hook behind KeySwitch's, an event of KeySwitch's own reaches the next hook 0.50 ms after it is sent instead of 0.54 ms on a Windows 10 laptop, and 2.7 ms instead of 2.9 ms in a Windows 11 virtual machine

## 0.76.0 — 2026-11-27

- Windows: a word converted while it is typed shows in the other layout about 40 ms sooner. The new letters used to wait 50 ms after the old ones were erased, for the window to take the new layout, and the word stood half erased meanwhile. Where the field was just read and showed the word, a short word whose keys all typed letters now gets its new letters as characters together with the Backspaces, right after the window has confirmed the layout. When a key is held down at that moment, when the word's keys typed signs (`,` for `б`, `;` for `ж`), for a longer replacement or one with keys typed after it, and in a remote-control window, the letters are typed as keys, as before
- For developers: `Injection::verified_in_field` says the field was read just before the typing and showed the word (the engine sets it from the plan's `context_field`, which the field check before typing demands). `ks_win::windows_backend::Inner::unicode_replacement` gives the letters as `KEYEVENTF_UNICODE` events for such a word alone whose every key typed a letter, up to `UNICODE_CORRECTION_MAX_EVENTS` events with the Backspaces, outside `REMOTE_INPUT_APPLICATIONS`; they go in one call after the switch (`send_layout_free`, which sets no `typed_until`) only while no key of the user's is down or held back (`no_user_key_on_its_way`), and the rest of `WINDOWS_LAYOUT_SETTLE_SECONDS` from the switch's confirmation is waited before the held keys are given back. The layout an early switch waits for is asked every `LAYOUT_SWITCH_FAST_POLL_SECONDS` for the first `LAYOUT_SWITCH_FAST_POLL_WINDOW_SECONDS` after the request

## 0.75.1 — 2026-11-25

- In Telegram a quote put into text already written stays a quote. Where the field can be read, a quote typed right after a word, a sign or pasted text closes a quotation, and one typed right before a word, a bracket or guillemets opens one: `привет"` and `"привет мир` after the caret was moved there with the arrows, Home, End or the mouse, after Delete or Backspace, and `"текст"` around a paste. Each of these became `@` and had to be put back with Pause one by one. A quote at the start of the line, after a space or a line break, between two spaces or before a comma still shows as `@` at once and opens the list of people, and erasing that `@` with Backspace and typing the quote again opens the list again. Pause on a quote kept so turns it into `@`. Where the field cannot be read, a quote typed after the caret was moved with the keys is left alone, as the word after such a move is
- For developers: `EngineCore::mention_place` decides whether a quote may begin a mention: the text the field shows on either side of the caret (`field_around_quote`, the quote not yet in it taken as typed where the caret is), the key typed before it, and a Backspace that has just erased the `@` shown for one (`mention_erased`, `key_after_erased_mention`). After the caret right after a mention may stand only nothing, a space, a line break or a sign of `MENTION_FOLLOWERS`. Technical events `mention_head_place` (where, what said so, whether `@` was shown) and `mention_head_left` (what came after a shown `@`). The trace tool answers a read of the field at a quote press, which the previous engine never made, with no field, and leaves these two events out of its comparison. `crates/ks-replay/tests/telegram_quotes.rs` holds the scenes: mentions, quotations typed with the text, quotes put around written text, pastes, and fields that cannot tell

## 0.75.0 — 2026-11-25

- For developers: sequence protocol 6 (`model/context_v3/protocols.json`, `SEQUENCE_PROTOCOL_VERSION`). It is protocol 5 and three gates of the candidate pair against the installed pair, in the default mode and each lexical profile (`InstalledGates`, the block `against_installed` of the first plans): over the correct first plans and the correct protocol-4 plans together, no more rows whose false early switch stays in the final text, and no more rows with a false early switch than the installed pair's and two (`FALSE_EARLY_ALLOWANCE`); and, only for a pair whose prefix model is not the installed one, of the wrong first plans no fewer switched inside the word and no fewer switched by an early correction by the fourth key (`EARLY_BY_KEY`). The earliness is also reported for the rows of each layout (`earliness_by_layout`). `validate_full_report` recomputes both blocks from the cases, a receipt publishes them and `validate_evidence` holds them to the earliness beside them; a receipt of protocol 5 keeps verifying as before and holds neither block. A test passes when every gate of both profiles holds (`Profile::every_gate_held`), and `ks-train promote` holds a report it reads back from its file to those gates, not only to what the report says of itself. The default mode types with the settings of an installation made before new ones were given the Shift keys (`replay::mode_settings`).
- A word typed right after the caret was moved with the keyboard is no longer left behind when the words after it are converted. In a field KeySwitch cannot read (a remote desktop window, a terminal), the first word after an arrow key, Home or End was never decided, and it stayed as typed even when the very next word was converted: End after a fix earlier in the line, then `b ghjdthm`, gave `b проверь` for `и проверь`. That word now waits for the word after it and is converted with it when the model converts the pair: `b ghjdthm` is `и проверь`, `d vs` is `в мы`, `gjnjv ghjdthm` is `потом проверь`, `nfr/ ghbdtn` is `так. привет`, with a pause for thought after the letter or in the middle of the next word as well, and when the Russian layout is picked by hand for the next word. With no word after it, before a word that stays (`b nginx`), or among English typed right (`option b is`) it stays as typed, as before, and Pause converts it by hand.
- For developers: `EngineCore::commit_word` lets a word that was not analysed because the caret had moved (`caret_unknown`) wait for its next word (`wait_after_caret_move`, `WaitingContextWord::after_caret_move`; `context_wait_started` with the reason `caret_moved`). It is settled only with that word (`resolve_context_wait`, the detector reading it beside the converted word as it reads any waiting word): `settles_on_pause` is false and `baseline` is None, so no pause decides it and `decide_with_kept_neighbour` leaves it beside a word that stays. A wait that ends unsettled keeps the word for a later conversion as before (`KeptWord::of_waiting`), marked `KeptWord::after_caret_move`, and `take_along` asks about it with the detector's reading beside the converted word (`planned_baseline`) rather than with the words remembered from before the caret moved. Seven recorded traces of the Python engine are removed, as the engine now does there what this change is for: in six of `test_caret_move.CaretMoveTests` (`test_a_word_typed_after_an_arrow_key_is_left_alone`, `test_only_the_word_right_after_the_move_is_held`, `test_pause_still_converts_the_held_word_by_hand`, `test_every_caret_key_counts_and_the_setting_turns_the_rule_off`, `test_field_reading_turned_off_leaves_nothing_to_ask`, `test_a_readable_field_answers_the_question_and_the_rule_stands_aside`) and in `test_context_policy.ContextEngineTests.test_wait_is_cancelled_on_edit_navigation_and_timeout` the word typed after the caret move starts a wait (`context_wait_started` where the Python logged the question it did not ask), and the traces compare the engine's state from there on. What they checked is in the scenes: every caret key holds the word after it, the setting and a readable field turn the rule off, the hotkey converts the held word, only the first word is held, and a caret move, an erasure and time end a wait. The public battery is written again (`crates/ks-replay/tests/fixtures`): one row differs in either mode, the first word of a stream that opens after a caret move, now converted with the word after it as its label has it. Scenes: `crates/ks-replay/tests/caret_moves.rs`.
- On Windows a correction typed into the window of a program that sends the keys on to another computer (TeamViewer, AnyDesk, RustDesk, Parsec, a VNC viewer, Remote Desktop, the console of a Hyper-V, VirtualBox or VMware virtual machine) is typed key by key, with a pause of 15 ms after each key: a twelve-letter word with its space takes about 0.4 s. The result of a selection hotkey and the keys typed while the correction was made go the same way, and a click in the middle stops the correction where it is. Typed in one burst, a correction could reach the other computer garbled, with letters lost and a later one repeated. Every other window gets the correction in one burst, as before. The pause is `applications.remote_key_interval_ms` in the settings file, from 0 (one burst) to 50; no settings window shows it.
- For developers: `ks_win::windows_backend::remote_input_application` knows such a program by the process name of the window in front (`REMOTE_INPUT_APPLICATIONS`, matched as the user's excluded programs are). `typing_pace` reads `applications.remote_key_interval_ms` from the settings the program gives the backend (`WindowsBackend::use_settings`), and `type_keys` sends one key to a `SendInput` call with that pause after it, looking before each key for a pointer press or a change of the place in front since the hold began; the held keys typed again after the correction keep the pause too. `InputBackend::typed_key_by_key` (false by default) says how the last correction was typed, and `correction_applied` logs it as `paced`; `ks-trace` leaves the field out when it compares a record with the Python engine's traces, which have none.
- A version, an address or a numbered point typed in Russian text with the dot key of the English layout gets every dot back: `версии 1ю5ю3` becomes `версии 1.5.3`, `адрес 192ю168ю1ю1` becomes `адрес 192.168.1.1`, `пункт 1ю2ю` becomes `пункт 1.2.`. Only the signs are typed again and the Russian layout stays on, as with a single sign (`пункт 2ю` became `пункт 2.`); with more than one sign the token was left as typed. Dots typed with the Russian layout's own key, `дом 3б` and two signs side by side (`1юю2`) stay as typed.
- For developers: `context_action_features::digit_dot_question` takes digits followed by one or more groups of `ю` and digits, the digits of the last group allowed to be none, each `ю` read as a dot in the other reading; the digit-dot head of the installed pair answers such tokens as it answers one sign, and `EngineCore::plan_from_decision` types each of their signs again in the English layout (mode `sign`). `ks-train select --class digitdot` takes a number with several dots or commas after a Russian word.
- Shift held one letter too long is fixed in more words. A word of three letters is fixed when it is one of the commonest of its language: `КАк` becomes `Как`, `ТАк` becomes `Так`, `ANd` becomes `And`; it stayed as typed. A sign after the word no longer keeps it: `КАк,` becomes `Как,`, and `NOt.` and `HEllo.` typed in the English layout, whose sign is a letter of the Russian one, become `Not.` and `Hello.` (they were not decided at all). Parts joined by a hyphen are fixed with the word: `КТо-то` becomes `Кто-то`. A word typed in the other layout is converted with its case fixed in the same correction: `VFibyf` becomes `Машина`, not `МАшина`, `ФТв` becomes `And` and `DCt[` becomes `Всех`. Undo puts back the keys as typed. Units, abbreviations with an ending, plurals of abbreviations and code stay as typed (`МВт`, `ОСи`, `PCs`, `IDs`, `GHz`, `VMware`, `IList.Count`): in the Leipzig word lists of Russian text every three-letter token of this shape whose fixed word prose uses at least 5 000 times was a slip of the writer, and every one written so on purpose is used far less.
- For developers: `EngineCore::fix_double_capitals` judges the text by `double_capitals_shape` (two capitals, lowercase letters, then lowercase parts joined by a hyphen and signs with no letter or digit) and the word by `double_capitals_fixed`; a word of fewer than `DOUBLE_CAPITALS_LEXICON_MIN_LETTERS` letters (from `DOUBLE_CAPITALS_MIN_LETTERS`, now 3) must also be met `DOUBLE_CAPITALS_SHORT_WORD_PROSE_MIN_COUNT` times in the table of prose counts of its language (`double_capitals_kept` with the reason `fixed_word_rare`). A word kept with signs the boundary model split off its end is fixed too, the case plan typing the signs again (`trailing`), and `completed_word` guards a token whose word is fixed so as it will stand once fixed (`guarded_text`): its second capital made the code guard take `NOt.` for an identifier. `fix_converted_capitals` fixes the case of the word a conversion types, in `commit_word` once the word waits for no neighbour; the plan keeps the keys typed in `replaced`, which undo and `revert_with_next_word` type back, and `CorrectionPlan::case_fix` is false for such a conversion (the notice says the layout was corrected). Two recorded traces of the Python engine are removed, as the engine now does there what this change is for: in `test_double_capitals.DoubleCapitalsTests.test_a_converted_word_keeps_the_case_it_was_typed_with--1` a word converted with two capitals gets its case fixed (`double_capitals_scheduled` where the Python logged none), and in `test_double_capitals.DoubleCapitalsTests.test_other_shapes_are_never_touched--4` a plural of an abbreviation of three letters is judged and kept (`double_capitals_kept`, reason `fixed_word_rare`), the text ending as before. Scenes: `crates/ks-replay/tests/double_capitals.rs`.
- A name Russian text writes with two capitals on purpose is no longer taken for Shift held one letter too long: `ВКонтакте` stays as typed, alone, in a sentence and before a sign (it became `Вконтакте`), and `DRjynfrnt` typed in the English layout becomes `ВКонтакте`. The lexicon knows such a name in lowercase and could not tell it from a slip; the names now come from the Leipzig word lists of Russian text, which keep a word's case: a word they write with two capitals at its start at least 5 times and at least as often as with one capital stays as typed. Typed one by one, 310 of the words of those lists were changed by the fix, 4 765 times in the lists; the one now kept is `ВКонтакте` (4 350 of them), and the other 309 are fixed as before.
- For developers: `double_capitals_fixed` keeps a word that the table of words written with two capitals on purpose holds (`resources/models/double-capitals-frequency.json`; `double_capitals_kept` with the reason `written_as_typed`), asked after every other reason, so that the table is read on the first word the fix would change and never at the start (`ks_context::context_model::WrittenCapitals`, `TermTables::written_capitals`); a table that does not load keeps nothing. `ks-train capitals` writes the table beside the capitals table (`--double-capitals-out`, `build_double_capitals`): the tokens of the Leipzig word lists of at least `DOUBLE_CAPITALS_MIN_LETTERS` letters, all Latin or all Cyrillic, two capitals and then lowercase letters, written at least `--minimum-count` times and at least as often as the same word with only its first letter a capital, with both counts and the digests of the lists; from the ten lists and the minimum of the capitals table it holds 61 tokens, and the capitals table comes out byte for byte as before. The Windows build stages the file with the other models.
- A Latin abbreviation or name joined by a hyphen to a Russian word is corrected part by part. Typed all in the English layout, `SQL-pfghjc` becomes `SQL-запрос`, `JSON-afqk` becomes `JSON-файл`, `GitHub-htgjpbnjhbq` becomes `GitHub-репозиторий` and `Type-C-rf,tkm` becomes `Type-C-кабель` (they became `ЫЙД-запрос`, `ПшеРги-репозиторий` and `Ензу-С-кабель`, or stayed as typed); typed all in the Russian layout, `РЕЕЗ-запрос` becomes `HTTP-запрос` and `ПшеДфи-репозиторий` becomes `GitLab-репозиторий`; and in the English layout picked by hand for the term, `SQL-pfghjc`, `Type-C-rf,tkm` and `key-afqk` become `SQL-запрос`, `Type-C-кабель` and `key-файл` instead of staying as typed. The capitals of the term made the whole token look like an identifier, so the word after the hyphen was never decided on its own, and a part of the term whose other reading is a Russian word (`C` reads `С`, `key` reads `лун`) made the term look typed in the wrong layout. Of 30 authored hyphenated tokens of this kind and of common hyphenated words, 26 now end as meant, against 10 before. Identifiers, assignments and addresses (`user_name`, `foo=bar`) and tokens all in capitals stay whole as before, a Russian abbreviation typed right (`ГОСТ-стандарт`) stays, and Pause converts such tokens as before. A term of several parts typed in the Russian layout before a Russian word typed right is corrected the same way: `Цш-Аш-роутер` becomes `Wi-Fi-роутер`, `у-ьфшд-рассылка` becomes `e-mail-рассылка` and `утв-ещ-утв-тесты` becomes `end-to-end-тесты` (they became `Wi-Fi-hjenth` and `end-to-end-ntcns`, or stayed as typed), and so does a term of one part the whole of which was converted, `зкщ-роутер` is now `pro-роутер`, not `pro-hjenth`. The Russian layout stays, and the undo hotkey puts the token back as typed. Of 104 authored sentences and tokens of this kind, in a browser field and in an editor, 96 now end as meant, against 52 before; of 456 hyphenated tokens of two to four parts typed right or all in the wrong layout, in either layout, none ends otherwise than before (`зкщ-ВО`, `pro-DJ` typed in the Russian layout, still becomes `pro-DJ`).
- For developers: `EngineCore::joined_head` and `EngineCore::decide_joined_head` let the code guard judge a token of joined parts with its letters casefolded (`joined_token_guarded`): a capital belongs to its part, which is judged on its own; a token all in capitals is judged as typed, as before (`MONGO-CTHDBCF` stays whole). A token typed in the English layout keeps the guard as typed where its part before the sign would be asked about alone (`joined_head_guarded`): `Vue-Router` stays, and its part after the sign is still asked about. A part before the last joining sign whose other reading is a word of its lexicon no longer leaves the token whole when it is a word of its own lexicon too (the detector weighs the two readings) or has fewer letters than `JOINED_PART_MIN_LETTERS` (`head_segment_settled` of a joined part, `HeadParts::Asked`): the model decides such a head, with the whole token or alone when it converts the whole token (`decide_joined_part`). `decide_joined_head` takes a part after the sign that is a word of its language (`word_of_its_language`; the lexicon holds no `репозиторий`) and whose other reading is no word of the other language, and a part before the last sign of several parts joined by the same sign, each letters whose other reading is letters, asked about as one (`Цш-Аш` of `Цш-Аш-роутер`); such a head is not asked about when every part of it is a word of its own lexicon whose other reading is none (`Ростов-на`). `commit_word` asks it about a token the model converted whole too (`whole_converted`, logged in `joined_head_asked` with `head_parts`), unless an early switch converted a part of the token while it was typed: when the model converts the head alone, that correction replaces the whole one, and no word before the token is taken along or asked again (`revert_with_next_word`). Pause asks the model nothing about the head and keeps the former rule (`joined_split`, `HeadParts::Settled`), and so does a head before a slash (`literal_head`). The recorded trace of the Python engine `test_joined_parts.JoinedPartTests.test_tokens_right_or_wrong_as_a_whole_are_decided_whole` is removed: the engine asks the model one question more there, about the part after the hyphen of `BB-fccbcntyn`, and every token of it ends as before. Scenes: `capitals_before_a_hyphen_belong_to_their_part`, `a_part_before_a_hyphen_the_lexicon_cannot_judge_is_left_to_the_model`, `tokens_right_or_wrong_as_a_whole_end_as_the_python_left_them` (the trace's tokens) and `a_term_of_several_parts_typed_in_the_russian_layout_before_a_russian_word_converts_alone` in `crates/ks-replay/tests/joined_words.rs`.
- For developers: the libraries are at their newest compatible versions (`cargo update`, 33 packages). `ruzstd`, which `ks-train` reads `.zst` sources with, is 0.9.1: a small crafted file no longer makes it take gigabytes of memory (RUSTSEC-2026-0344). `miniz_oxide` is 0.9, the version `flate2` already brought, so the lock file holds one version of it. `gio` 0.22.11 says an application may have no executable (`AppInfoExt::executable` returns an `Option`), and the list of applications in the settings gives such an application an empty executable name. The licence lists in `packaging/third-party-licenses` are drawn again.
- KeySwitch keeps less in memory, with every decision as before. On Windows the program holds about 36 MiB a minute after its start instead of 46 MiB (committed memory, Windows 11, three starts each). On Linux the whole process takes about 110 MiB instead of 230 MiB, and 71 MiB of memory of its own instead of 106 MiB: GTK no longer opens OpenGL with the display, which mapped about 100 MiB of graphics libraries for a program that has no window most of the time. The windows are drawn by GTK's cairo renderer; a user who sets `GDK_DISABLE`, `GDK_DEBUG` or a `GSK_RENDERER` other than `cairo` keeps their choice.
- For developers: the models are kept more tightly, and what they answer is the same to the bit (the engine's reports and logs of a user's field batteries, with Hunspell and without, are byte for byte those of the tree before). The intent model keeps only its weights that are not zero (two thirds are zero). A context weight is a whole number of steps of one billionth in an `i32` (`WEIGHT_STEPS_PER_UNIT`; the trainer writes weights rounded to nine decimals), checked at loading to give back the very float its text parses to, and kept apart as parsed when it does not. Flat tables keep their names in the order of their hashes, with no table of the order beside them. The gram keys of the orthotactic model drop the codes of their bucket. The prefix index shares the lexicon table its model already holds, and the capitals table is sorted flat tables in place of a `HashMap`. On Linux `platform::install` fixes glibc's threshold for mapping a block of the heap on its own (`HEAP_MMAP_THRESHOLD_BYTES`): left to move, it rose while the models were read and later tables stayed in the heap as holes. On Windows the heaps hand their free memory back once the engine is built (`HeapSetInformation` with `HeapOptimizeResources`).
- A pause after the first letters of a frequent word no longer converts them. `ес` in the middle of `если` became `tc`, `оши` in the middle of `ошибка` became `jib`, and the rest of the word was typed in the layout that left. Two or three letters after a word of the same layout already waited for the end of the word when many words begin with them; few words begin with `ес`, but `есть` and `если` are among the most frequent words of Russian. Such letters now wait too.
- For developers: `EngineCore::word_begun` takes a start that fewer than `PAUSE_WORD_START_MIN_WORDS` words of the lexicon begin with when the words of prose that begin with it are met `PAUSE_WORD_START_PROSE_MIN_COUNT` times together in the table of prose counts of the typed layout's language (`context-term-frequency.json`); a layout with no such table (`prose_of`) keeps the count of words alone. A command of two letters typed after a Russian word (`сс` for `cc`) is converted at a pause as before. Scene: `a_pause_after_the_first_letters_of_a_word_decides_nothing` in `crates/ks-replay/tests/guards.rs`.
- KeySwitch starts faster and keeps less in memory, with every decision as before: the engine is built in about half the time (978 ms against 542 ms on a Linux desktop) and holds 41 MiB of models instead of 49 MiB. The lists of word counts the typo correction reads are kept front-coded (5.0 MiB instead of 12.9 MiB) and read beside the other models, the context model's tables are parsed from the file's bytes, and the letters of Russian words are casefolded from a table.
- Typing reads the field being typed in less often, with every decision as before: the early switch read the field at almost every letter of a word, and now reads it once a word and takes the text before and after the word from that read for the later letters, as it does not change while the word is typed; the correction still reads the field again before it types. On Windows, where a read of a field is a dozen calls into the program that owns it and reads were half the processor time of typing, the first letter of a word no longer reads the field only to learn whether it is a password field: it asks the program just that, in one call. Over the same typed text the field is read 0.31 times a key instead of 0.77 on Windows and 0.48 elsewhere, and on Windows asked 0.17 times a key whether it is a password field.
- For developers: `EngineCore::early_field` keeps the field `early_prefix_field` read at a letter of the word that found the word there (`EarlyField`: the word's first key, the field, the letters then and whether the text before the caret filled what a read keeps), and `EarlyField::at` gives it as a read at more letters would, shortened at its start where the text filled the read's limit (`FIELD_CONTEXT_MAX_CHARACTERS`); a word shorter than at the read, another first key, or a key that edits (Backspace, Delete, a click, a move of the caret, a shortcut) reads the field again. An early switch planned on the field kept at an earlier letter that the check before typing refuses (`execute_correction`: the field changed since it was kept, a selection, another field of the window) is dropped as a read at that letter dropped it (`early_switch_dropped`, reason `context_field_changed`) and the word stays tracked to its boundary; a refused switch planned on a field read at its own letter forgets the word as before. The replay of the Python engine's traces passes the reads of the field the Python made and the Rust engine did not (`skip_field_reads`); a read the Python never made is still a difference. `FieldReader::sensitive` and `ManagedFieldReader::sensitive` say whether the focused field is a password field, by default from a read; the first key of a word asks only that. `PlatformFieldReader` takes the platform's answer without touching the status of the last read, and goes through `read` for a failed reader and a password field the compositor draws; `WindowsFieldReader::sensitive` asks the focused element's process and password flag in one cached request (`sensitive_request`). AT-SPI keeps the read: GTK 4 shows a hidden entry as plain text whose characters are masks, which only the text tells.
- For developers: `WindowsFieldReader::sensitive` takes the element held from the request before as `read` does (0.74.4), through the same `focused`; the held element remembers whether it came with a read's cache (`Held::readable`), so that `read` does not take an element a password question looked up without its text pattern, and the password question's lookup asks the framework and the window too (`sensitive_request`).
- For developers: `ks_context::typo_correction` keeps its count lists in blocks of 16 forms, each form after the number of bytes it shares with the one before (lookups answer as the inflated lists did, checked on all 628 524 words and 2.2 million one-letter edits), and the engine reads them on a thread of their own (`engine/handle.rs`); `flat_table` and `context_model` parse the weights and count tables from the file's bytes, read whole and dropped once built; `ks_text::pystr` casefolds the Cyrillic block from a table filled by the same function; `ks_text::pynum` writes a checksum float without the second, correctly rounded formatting when no tie between two shortest decimals is possible (every weight of the shipped model and 40 million other doubles are written as before); `ks_lang::packed_grams` sorts the gram keys as big-endian integers; the counts of Russian endings and beginnings copy an affix once, when it is first met.
- A new installation works the Shift keys as the best-known Windows switchers do: a lone tap of either Shift switches the layout, a double tap converts the last word (or the selected text, when no word is there to convert) as Pause and Shift+Pause do, and both Shifts pressed together turn automatic switching off or on, as the pause item of the tray menu does, with a short notice at the caret. An installation updated from an earlier version keeps its settings exactly: the new keys are offered on the hotkeys page and are off there. A first start is told by the program's empty settings and data folders; any file of an earlier start there (settings, rules, history, hints, the log) means an update, so a user who never changed a setting is not taken for a new one. The first hint of a new installation names the keys and the page where they are changed.
- The setting «Переключать раскладку одной клавишей» offers «Любой Shift» besides the four keys, and two settings come next to it: «Двойное нажатие переводит слово» and «Оба Shift выключают автопереключение». A double tap takes back the layout its first tap switched before it converts, so the layout ends as after Pause, and it offers no switching rule. Both Shifts are left to the system where its keyboard settings already use them (the XKB options `grp:shifts_toggle`, `shift:both_capslock`, `shift:both_capslock_cancel`, `shift:both_shiftlock`, read from the X server, GNOME and KDE), and the settings window says why the setting is unavailable there; a layout the system switches while both keys are down leaves automatic switching as it was too. On macOS, which has no Pause, the double tap is a conversion with one hand; Control+Option+K stays.
- On Windows a double tap of Shift converts the word typed in either layout, with the taps made at any pace. Windows sends a window a release of Ctrl each time the window takes the English layout, with no press of Ctrl before it, and a tap switches the layout: that release was taken for a key pressed after the word, which gave the conversion up, and between the taps it ended the double tap, so that the second tap only switched the layout back. On Windows a key released that KeySwitch never saw pressed now goes on to the window without counting as typed.
- A word KeySwitch converted by itself, erased with Backspace and typed again as it was first typed, is remembered and is no longer converted. `тыгыдык` typed in the Russian layout became `nsuslsr`; erased, and typed again as `тыгыдык` with the Russian layout picked by hand, it stayed, but the next `тыгыдык` was converted again, and so every time, since a single Pause or undo teaches nothing and a rule came only from the rule window. Now the word typed again becomes a rule «Не переводить» for the layout it was typed in, listed with the other rules, and a notice at the caret says «Слово «тыгыдык» запомнено: больше не переводится.» with «Отменить», which removes that rule. The notice reports what was done, so it shows each time, with the hints turned off too. It counts when Backspace erases at least one letter of a word converted at its end, at a pause or by the early switch while it was typed, and the next word typed at that place, before a click, a caret move, another window or Enter, has the same letters, in any case, in the layout first typed in; while that word is typed, neither the early switch nor a pause converts it. Typing the converted form again accepts the conversion and remembers nothing, and so do Backspaces begun within 0.6 seconds of the conversion, sooner than the word can be read. Typo corrections, manual conversions and case fixes are not remembered this way. The setting «Запоминать слово, набранное заново после исправления», beside the rules, turns it off, and with the rules turned off nothing is remembered.
- For developers: `ks-train promote` checks, before any byte of either sealed test, every condition under which the developer-chat test is read, by the read itself (`DevchatRequest::check_only`): the candidate's development result, its floors, the runtime and the three pairs it was made with, the pinned messages, and enough fresh messages for a read. It checked the floors alone, so a development result made before the last change of the pinned sources, or a test with too few fresh messages, stopped a promotion only after its Tatoeba test was read.
- For developers: a change of layout erased and typed again is remembered by `EngineCore::settle_erased_layout`, called in `commit_word` before the word is decided. `remember_correction` keeps the word of an automatic change of layout (`corrected_word_of`, `EngineCore::corrected_word`, a `CorrectedWord`), and `after_correction`, the count of characters after a typo correction until now, counts after it too; `note_backspace` hands a word reached to `layout_correction_erased` (`layout_erased`), and a word changed while it is typed, by a pause or the early switch, is the whole word being typed (`corrected_in_progress`, `end_corrected_word` at its boundary). `retyping_erased_word` holds the early switch (protection `retyping_erased_word`) and a pause (`pause_correction_skipped`, same reason) while the letters typed there begin the word as first typed. The rule is logged as `retyped_word_remembered` (with the mode of the plan and `erased_after_ms`), a word typed again but not remembered as `retyped_word_not_remembered` with the reason `erased_before_seen`, `rule_exists` or `not_stored`, and «Отменить» as `remembered_word_forgotten`. `TYPO_ERASE_UNSEEN_SECONDS` is `ERASE_UNSEEN_SECONDS` and holds for both, `typo_erase_unseen` is `erase_unseen`. `Shared::subscribe_remembered` hands the windows a `RememberedWord` (the rule, and `forget`); the hints have a trigger for it, `Trigger::Remembered`, whose hint is a notice (`Hint::notice`, `REMEMBERED_HINT_ID`): no limit of the hints, the hints setting or `hints.json` holds it, it takes the place of a hint on screen, and its second button is «Отменить» (`HINT_UNDO_REMEMBERED_LABEL`, `Scheduler::notice_word`). The setting is `detection.remember_retyped`, one of the settings the Python program never had. `crates/ks-replay/tests/remember_retyped.rs` has the scenes, and the live tests of X11, Windows and macOS remember a word and take it back with a click on «Отменить».
- For developers: `detection.layout_switch_key` takes `Shift` (`EITHER_SHIFT_KEY`) for either Shift, and one key keeps one role across it: a conversion key that is a Shift of either Shift is left to the switch (`configured_convert_last_key`), and `single_key_conflict` names the key the other setting holds. Two settings join the table, `detection.double_tap_converts` and `detection.both_shifts_toggle`, both off by default and listed in `SETTINGS_SINCE_PYTHON`, so the recorded traces of the Python engine replay as before.
- For developers: `ks_config::installation` tells a new installation from an earlier one: `note_start` looks at the settings and data folders once, at the very start of `main` on every system, before the log is opened; `Hints::start` counts what it found besides the files it checked before, and a `Startup::Fresh` gets `give_new_installation_keys`, which writes the three values into the settings file (`NEW_INSTALLATION_*`), so a later change of the defaults moves neither them nor the installations that never had them. The defaults themselves are unchanged.
- For developers: the engine keeps a tap of the layout switch key that switched the layout (`SwitchTapped`) until a second tap within `LAYOUT_DOUBLE_TAP_SECONDS` of it, and keeps both Shifts on their way to the chord (`ShiftChord`, `track_shift_chord`, at most `BOTH_SHIFTS_MAX_SECONDS`); `forget_taps` ends all three where a tap ended before. A double tap is `schedule_conversion(keycode, true)`: Pause, and with nothing typed to convert `convert_selection_or_switch`, which hands back to Pause a refusal of the selection command that found no selection or could not read it. The toggle hotkey and the chord share `toggle_enabled`; `Shared::subscribe_auto_switch` tells the platforms of a chord, and the hints show it as a notice at the caret (`EngineInput::AutoSwitch`, `AUTO_SWITCH_NOTICE_ID`), shown each time and with the hints off too, until its «Больше не показывать».
- For developers: `InputBackend::system_takes_both_shifts` says whether the system answers both Shifts itself (false by default); the Linux backends ask `ks_linux::system_keys`, which reads `_XKB_RULES_NAMES`, GNOME's `xkb-options` and KDE's `kxkbrc` (`system_keys_native` reads the system and is in `packaging/coverage-native.txt`). The scheduler of the hints lets a due hint with nothing to say go and shows the next one at once, and a hint's text may be empty when the keys it tells of are not set (`shift_keys`, the first hint of a new installation). Scenes: `crates/ks-replay/tests/shift_keys.rs`.
- For developers: the Windows hook passes a key-up of a key it never saw go down (`orphan_release` in `answer_native`), unless another program sent it, to the window and not to the engine's listener. Windows sends such a release of the left Ctrl (scan code 0x21D, not marked as injected) as a window takes the English layout: a probe hook on Windows 10 saw one each time a window took the English layout (12 of 12) and none when it took the Russian one (0 of 12). The engine took it for a Ctrl typed: queued when a double tap's conversion began, after the switch back to English the double tap makes, it gave the conversion up (`correction_aborted`, `unsafe_input_after_word`, `unsafe_key` `modifier`), and between taps whose first switched from Russian it ended the double tap (`follow_layout_tap`). The engine is unchanged, and so are Linux and macOS. Tests: `a_key_up_of_a_key_never_seen_down_goes_to_the_window_and_not_to_the_engine` in `crates/ks-win/src/windows_backend_tests.rs`; `a_double_tap_sent_at_once_converts` in `crates/ks-replay/tests/shift_keys.rs` (four Shift keys queued at once, the second tap stamped with the layout before the first switched it); the live test on Windows converts the word back with a second double tap made at a person's pace from the Russian layout. The coverage job on Windows does not run that live test (it has no installed program to drive); the installer jobs do.
- For developers: the context model can carry a head for a word of the message-start head's class that no lexicon of the profile and no identifier index knows in either reading and that is no command mistyped (`feel|`, `context_action_features::feel_question`; `ContextEvidence::source_near_identifier`, `context_policy::one_edit_from_identifier`: a Latin word one letter more, less, replaced or swapped from an identifier). It reads how well the word fits each language a key at a time, as the orthotactic model scores it for its plausibility feature (`ContextEvidence::ortho_typed_mean` and `ortho_other_mean`, set by `evidence_for_decision` through `context_policy::ortho_judgement`), and only where the gap of the two readings decides (`FEEL_DECISIVE_GAP`): the band of the gap and the gap with the band of the typed reading's fit, by direction. The recipe's `feel_curriculum` frames such words alone in a field, typed both ways: focus words of the split's documents no lexicon knows, and words made up from the split's share of the prose tables by joining the syllables of two words or changing two letters of one into others of their kind (`curricula::feel_word`), but no made-up frame whose letters decide against its label; the words of the sets the head is measured on are left out by digest (`model/context_v3/feel-held-out.json`). The recipe of this cycle does not fit the head (`model/context_v3/recipe.json` names no `feel` head and no `feel_curriculum`): on development words typed as meant it did not answer better in both languages, so the pair has no weights for it and answers such a word as before.
- For developers: `ks-train promote` holds the sealed test's counts to the damage floors of the program's quality test (`crates/ks-train/tests/data/quality_floors.json`: correct rows spoiled, execution errors, length and correction layout mismatches, by default and with the early switch off) before the developer-chat test is read and before anything is installed, and reads the file before any test byte. A floor `RECEIPT_MAX_CORRUPTIONS_NEXT_PAIR` holds the candidate where the installed pair was let through with more.
- For developers: `ks-train evaluate --unsealed --cache <folder>` reads back the replay of a pair that the same program already made on the same development sample with the same models and resources (`replay_cache::ReplayCache`), so that an experiment on one model replays only the pair it changes. A sealed test refuses a cache.
- For developers: the prefix trainer can choose its epoch by the mean key of the switch (`"epoch_selection": "mean_key"`), on development alone. In each epoch each direction of typing takes the first threshold of the grid at which no development word typed as meant converts in either lexical profile; the epoch is the one with the lowest mean key of the first switch of the development words typed in the other layout (a word never switched counts the key after its last letter), the two directions added, among the epochs that are in neither direction later than the model the recipe names as their floor and switch no fewer words by the fourth key (`floor_model`, `floor_model_version`, `floor_threshold`); epochs within 0.01 key of it are equal, and of those the lower development loss, then the earlier epoch, wins. The patience of the fit watches that measure and the development loss. Calibration is read once, for the chosen epoch: each direction's threshold is the first of the grid, not below its development threshold, at which no calibration word typed as meant converts in either profile and enough of the others convert before their end. It is scored by the program's own scoring of the artifact as written and read back, and the fit refuses if the trainer's kernel counts otherwise at the development thresholds on development or at the chosen ones on calibration. `--development-only` leaves calibration unread, for comparing recipes. A recipe may name the size of each direction's cell (`minimum_words_per_direction`, `minimum_hard_words_per_direction`), which development and calibration must each hold, and a fit on a smaller one is refused. Such a model carries both thresholds (`conversion_thresholds`, the scalar threshold is the larger); the engine converts at the threshold of the layout the keys were typed in and logs it with each `prefix_decision`.
- For developers: a prefix fit that reports its classes keeps the scores of its development and calibration sequences beside the seal (`scores.json.gz`), and `ks-train prefix-report` makes its `classes.json` again from them without a fit; the report gives calibration in numbers only. `ks-train prefix-probe` measures a prefix model without the engine on development or on a list of words, never on calibration or on the acceptance split: for each direction and each threshold of the grid, on which key the first switch came and how many words typed as meant were switched, how many distinct words typed as meant its own thresholds convert at any prefix it is asked about (`false_words`), from the third letter with `--minimum-characters 3`, and with `--numbers-only` no text of a word. `--frames-cache` keeps a split's frames by what they are made of (the program, the resources, the lexicons, the parents and the rules), so that experiments that change only the training read them back.
- For developers: `ks-train prefix-acceptance build` makes the acceptance samples of a prefix candidate once, before it is frozen: A1 the paired words of the word corpus's acceptance split typed in the other layout, A2 the same typed as meant, A3 its tokens typed only as meant and its hard paired words typed as meant, and N1 and N2 the words of plain text (the development split of frozen base corpora, with `--base-calibration` their calibration split too, and files of text) of four letters or more of one layout, without the words an exposure inventory, a held-out sample or the acceptance split holds, typed in the other layout (N1, words whose keys are letters both ways) and as meant (N2); the engine types every row of A1 to A3 and a share of N1 and N2 drawn by hash, and the samples are refused under the sizes asked for; a row the replay cannot type is left out and counted, and the words of N2 are counted by source, those of the development documents listed apart. `ks-train prefix-acceptance run` types every row first in an empty field, a space after it, in the default mode of sequence protocol 5 and in both lexical profiles, for each pair named (A3 once more with the prefix model's term lists closed to its tokens), fails on a row it cannot type, and writes numbers only: how early each pair switched by direction (the mean key from corrections of kind early and of any kind, switches by the fourth key and inside the word by rows and by distinct words), its false early switches, those that stay and its corruptions by distinct word, also on A2 alone and N2 alone, and the gates of each pair against the reference. `EngineParts::prefix_terms` hands an engine term lists built once, and `PrefixTerms::without` closes them to some tokens; the replay harness builds them once for all its engines, a sequence evaluation once for each profile when a prefix model of the pairs reads them, and `Replayer::with_prefix_terms` gives its engines the ones it is handed.
- For developers: prefix feature schema four (`TERMS_PREFIX_FEATURE_VERSION`). It adds to schema three the term lists the program already loads, with the counts of the term table (`prefix_terms::PrefixTerms`: the identifier lexicon, the protected tokens and both columns of the table, without the tokens whose keys read as a word of the other layout's lexicon), each reading's own orthotactic score per key, and the longest whole word or term the typed keys begin with and what follows it. The engine builds the lists once, as it starts, when such a model is installed (`EngineCore::prefix_terms`). A fit can leave the lists out of a share of its training families (`closed_term_families_per_mille`), so that a token missing from them is not taken for a word of the other layout.
- For developers: the word corpus of the prefix model, schema three of its config (`model/prefix_v3/config.json`), is drawn again under a namespace no earlier draw used. It marks the words that are hard by their first keys (their own layout's orthotactic channel reads the first four keys worse than for four fifths of the words of their language; class `low_keys`), holds in development and in calibration at least 3 000 words typed as meant in each direction, 1 000 of them hard, and keeps an acceptance split that no fit reads and that takes every word of its families. Its files are not tracked: `ks-train prefix-corpus` rebuilds them from the pinned sources and checks them against the receipt `corpus.json`, as a treebank of its base is under CC BY-NC-SA; `--rebuild <folder>` makes them again into a new folder and is refused unless its receipt is the tree's byte for byte. Lists of words, one a line, can be held out of a freeze beside the development samples.

## 0.74.4 — 2026-11-21

- On Windows and macOS the program's window thread is no longer woken at every key typed. The engine updates its state at each key with the word typed so far, which neither the tray icon nor the settings window shows, and each update was handed to them and to the hints to redraw the same; now the tray and the settings window are handed only a change of what they show (whether the program runs and switches, the layout, the count of corrections, the last action or error), and the hints only a start or a stop of the engine, on every system.
- For developers: `ks_ui::windows_ui_model::ShownStatus` lets on an engine snapshot only when it changes what the tray and the status of the settings window show (`running`, `enabled`, `current_group`, `correction_count`, `last_action`, `last_error`); the Windows and macOS apps subscribe through it. `ks_ui::hints::subscribe` posts `EngineInput::Snapshot` only when `running` changes: the hints read nothing else of it, and their timer ticks while a hint waits or shows. The Linux app is unchanged, as its settings window shows the word typed so far.
- Windows: typing no longer opens the program in front about twice a key to learn its name, and no longer asks the window in front for its class at each key to learn whether it is the taskbar. The name is kept for the window and its process, and the class for the window, until another one comes to the front. On a test machine the name alone took 0.40–0.46 s of processor time per 1000 keys typed.
- For developers: `NativeWindowsAPI` keeps the last answer of `active_application` (the window, its process and the program's name; a failed answer is asked again) and of `window_class` (the window and its class; an empty answer is asked again).
- Windows: reading the field being typed in no longer starts a thread in KeySwitch each time. UI Automation, through which the field is read, keeps a thread for the connections to the programs a client reads, and ends it when the client lets go of the last thing it holds there; KeySwitch let go of everything after each read, so every read started a thread and ended it. KeySwitch now keeps hold of the last field it read until the next read. On a test machine typing 1529 keys into Notepad had started and ended 729 such threads, about 0.35 s of processor time per 1000 keys; 500 reads in a row with the field held started none, and a read took 14 % less processor time, with every answer of the field as before.
- Windows: in classic programs (Notepad, the edit fields of ordinary windows and of Windows Forms) KeySwitch no longer looks up which field has the focus at each read of the field: it asks the field it read before whether it still has the focus, which costs about an eighth of the lookup, and looks the focus up only when the answer is no. Looking up the focus was half the processor time KeySwitch spent on typing. Browsers and Electron programs are looked up as before: their fields say they have the focus while it is in the address bar, another tab or the developer tools.
- For developers: `WindowsFieldReader` keeps the focused element of its last read (`held`, a reference of its own through `ComPtr::add_ref`) until the next read has its element, and lets it go in `close`; the timeouts of every call are as before. The thread is UI Automation's I/O thread (`uiautomationcore.dll`, `OverlappedIOManager::StaticIoThreadProc` by Microsoft's public symbols), which ends when the client's last connection closes; neither the timeouts (`put_ConnectionTimeout`, `put_TransactionTimeout`), the apartment nor `IUIAutomation6`'s connection recovery changed it. `WindowsFieldReader::focused` takes the held element (`Held`: the element and the window it was asked for) when its framework is one of `UIA_FOCUS_TRUSTED_FRAMEWORKS` (`Win32`, `WinForm`, from `UIA_FrameworkIdPropertyId` in the lookup's cache), it is itself the window the read is for (`UIA_NativeWindowHandlePropertyId`, `Focused::window`: a field drawn inside a window is never trusted, whatever its framework), and `still_focused` (`BuildUpdatedCache` with `HasKeyboardFocus` and `IsPassword`, `focus_request`) says it has the focus; the password flag is then the check's. The check after the text of a read is `still_focused` for such an element, an element destroyed since (`UIA_E_ELEMENTNOTAVAILABLE`) counting as a field changed, and the lookup with a comparison of runtime ids for any other, as before. In checks after moves of the focus in a VM (Tab and clicks between fields, another program, an element destroyed, a field turned into a password field) the trusted frameworks never answered for a field that had lost the focus; Chromium (`Chrome`) did after Ctrl+L, a switch of tab and a move into DevTools, so it is not trusted.

## 0.74.3 — 2026-11-19

- The undo hotkey puts back the whole of a hyphenated token whose start the early switch converted while it was typed. `ьщтпщ-сервиса` typed in the Russian layout became `mongo-сервиса` as before: the early switch made `mongo` of its start and the word after the hyphen went back to Russian at the space. Undo took back only that word, and left `mongo-cthdbcf` in the English layout; it now puts back `ьщтпщ-сервиса`, every key as it was typed, as it does after the early switch of a word without a hyphen.
- Windows: typing takes less processor time, and the keyboard hook holds each key a little shorter. The hook asked for the window in front up to four times for every key and translated every key twice in both layouts; it now asks once and keeps the characters a key gives in each layout. The text of the field being typed in is read with one request for the field's properties and text instead of one request each. On a test machine typing took about 9 % less processor time, the hook held a key about 14 % shorter, and a read of a field took 9–21 % less time, with every answer of the field as before.
- For developers: when the part after a token's joining sign converts at its boundary back to the layout an early switch left while the token was typed, `commit_word` corrects the whole token with `EngineCore::whole_token_from`: the part before the sign in the switch's layout, the sign and the rest in the layout the token was begun in (`CorrectionPlan::kept_tail`), and every key in that layout for undo (`CorrectionPlan::typed`); signs split off the token's end go with the rest, and a boundary the converted part would take as another sign (`replay_sign_with_word`) leaves the part corrected alone, as before. `crates/ks-replay/tests/joined_words.rs` types the cases and their undo.
- For developers: the Windows keyboard hook asks `foreground_window` once a call and `foreground_layout_of` for that window's layout, and `Inner::translated` keeps what `translate_key` gave by virtual key, scan code, modifiers and layout (at most `TRANSLATIONS_KEPT_MAX`, then they are dropped and asked again); the translation passes `TO_UNICODE_KEEP_KEYBOARD_STATE_FLAG`, so the same arguments give the same characters. The UI Automation reader asks for the focused element with its process, password flag, automation id and text pattern in one cache request (`cache_request`), and for the check after the text with the password flag; where the cache gives no answer it asks as before, and the range after the caret is the caret's own range.

## 0.74.2 — 2026-11-19

- An English term typed in the Russian layout and joined by a hyphen to the Russian word after it is converted alone: `зкщ-тарифу` becomes `pro-тарифу`, `ыущ-оптимизация` becomes `seo-оптимизация` and `ьщтпщ-сервиса` becomes `mongo-сервиса`, the word after the hyphen stays as typed and the layout stays Russian. Neither reading of the whole token is a word, so the token was left as typed, while `зкщ` alone became `pro`. The part before the hyphen is now asked about alone when the part after it is a word as typed; Russian words joined by a hyphen (`что-то`, `экс-чемпион`) stay as they are, and the undo hotkey puts the token back as typed.
- For developers: `EngineCore::decide_joined_head` asks the context model about the part before a token's only joining sign when the token is kept whole and ends at a space, the part after the sign is a word of its lexicon as typed and settled so (`head_segment_settled`), and the part before it is letters in both readings and no word of its own lexicon that its other reading is not (`по` of `по-разному` is not asked about); converted, the correction types that part in the other layout and the sign and the rest again as typed (`CorrectionPlan::kept_tail`), so the layout stays, and the token no longer waits for the next word or goes along with it. Each question is logged as `joined_head_asked`. The recorded trace of the Python engine that left such a token whole (`test_joined_parts.JoinedPartTests.test_a_head_that_may_be_a_wrong_layout_word_leaves_the_token_whole`) is removed; `crates/ks-replay/tests/joined_words.rs` types the case, `ьщтпщ-сервиса` among them, and its undo.
- For developers: the Windows end-to-end test minimizes the windows of Windows Terminal before it runs, as it closes the host of web apps: the Windows 11 Arm runner image of 15.11.2026 opens the terminal at sign-in in front of the test's window, and the test's keys went to it. The windows are minimized, not closed, since the terminal may host the runner's own shell.

## 0.74.1 — 2026-11-19

- A term of letters and digits typed in the Russian layout with a comma or a full stop after it is converted with its sign: `шзм6б` before the rest of a Russian sentence becomes `ipv6,` and `ч64б` becomes `x64,`, as `шзм6` alone became `ipv6`. The comma typed in the Russian layout is the letter `б`, and with it the token was no token of letters and digits to the model, which left it as typed. A digit and a letter of Russian text (`5б`) stay as they are.
- A letter pressed while KeySwitch corrected the word before it, and let go once the correction was typed, no longer makes it forget the sentence: the next word is decided with the text before it. `для шзм6 и socks5` typed in the Russian layout became `для ipv6 b socks5` when `и` was pressed as `шзм6` was converted: the key-up of that letter was taken for a click, the words before it were forgotten, and the lone `b` was left as typed.
- For developers: the letters-and-digits head's question and evidence set aside one comma or full stop at the end of the Latin reading typed with `б` or `ю` (`context_action_features::without_trailing_sign`), as the term head does; `crates/ks-replay/tests/alnum_signs.rs` types the case through the engine.
- For developers: a correction no longer clears the observed text when more events reached the hook than it held back (`context_reset_reason` `held_text_or_unknown` is gone from `correction_applied`): the key-up of a key held back and let go once the keyboard is free passes the hook and is no text, and a click clears the text itself when the engine takes it. `crates/ks-replay/tests/integrity.rs` types the scene both ways (`after_correction`, `click_during_correction`).

## 0.74.0 — 2026-11-18

- Linux: the tray icon appears when the panel starts after KeySwitch. Started with the session, KeySwitch can be up before the desktop's panel; its icon then found no panel to register with and stayed away until KeySwitch was started again. It now registers as soon as a panel is there, and again whenever the panel starts again.
- A typo correction erased with Backspace is not made again on the word typed in its place. A word typed as it was meant and corrected anyway (`мржно`, a name or a word of slang, became `можно`) was erased and typed again, and corrected again, as often as it was typed; only the undo hotkey got out. Erasing just the last letters and typing others went no better: the letter the correction had changed earlier in the word stayed, and the word was corrected back to the same wrong word, by a change nobody could see. Once Backspace erases a letter of a typo correction, the word next typed there is left as it is typed, and if it is the word as first typed, it becomes the user's own word, as after undo, and is not corrected later either. A click, a caret move, another window or Enter end this, and the next word is corrected as any other. Backspaces begun within 0.6 seconds of the correction, sooner than the corrected word can be read, were pressed to fix the slip as typed: reaching the corrected word, they leave it to be corrected as any word.
- The undo hotkey takes back the last automatic correction also once the next words are being typed. A wrong correction is often seen only a word later, and the hotkey then did nothing: it reached a correction only across the spaces after it. It now deletes back to the corrected word, types it as it was typed, and types the text after it again as it stood, in the layout it was typed in, where the keyboard stays; the word in progress goes on. It does so while KeySwitch knows that text key by key: up to 24 keys after the word, typed within 10 seconds of the correction, letters, digits, spaces and `.,!?:;-` alone, with no Backspace, arrow key, click, shortcut, Enter, Tab or other window in between, and no two spaces or two signs in a row, which editors may turn into something else; where the field can be read, it must show that text before the caret. Otherwise the hotkey does what it did. Pause still converts the last word, which a word typed after the correction now is; Pause after a typo correction and the spaces after it puts the word back as typed, as the undo hotkey does there, instead of converting the corrected word to the other layout.
- A typo is corrected only into a word of written text, and only when written text chooses it as clearly as the subtitle counts do. The word a slip is undone into came from counts of film subtitles alone, and those hold stumps of words a line's end cut (`кажетс`, `сегодн`) and names films say (`форман` for `формар`, meant as `формат`), so a word was corrected into something that is no word; and they count what films say: `сьрока` is one slip from `сорока` and from `строка`, and became `сорока`, which films say more often, though written text says `строка` far more often. The choice is now confirmed by the counts of words in written text the program already ships (`context-term-frequency.json`): the word must be counted there ten times or more, and of the words one slip away that written text counts it must be the likeliest, three times as likely as all the others together, as in the subtitle counts. A slip the two lists undo alike is corrected as before. On development texts this keeps 97 % of the right corrections and leaves out 62 % of the wrong ones (38,924 right and 127 wrong of 55,633 slips, against 40,121 and 337), and corrects 17 words of correctly typed Russian sentences instead of 41 (627,393 words).
- A word left as typed only because its layout was picked by hand is pointed out when the model would have converted it. Switching to English and typing `gfgefcs` to see whether the program works leaves the word as typed, since a layout picked by hand protects the next word; nothing said why, and it looked as if KeySwitch did not know the word `папуасы`. A hint at the caret now says so and names the conversion hotkey. It shows each time this happens, no more often than the other hints (one in ten minutes, three a day), until its own «Больше не показывать», which leaves the other hints on.
- A pause after the first two or three letters of a word no longer converts them. `ин` in the middle of `инструкция` became `by`, `уд` became `el`, `рез` became `htp`, and the layout changed under the rest of the word: the letters were judged at the pause whenever their other reading was a word of English. Letters that at least a hundred words of their own language begin with, typed after a word left in the same layout, now wait for the end of the word, which is judged as before. Letters typed in another layout than the word before them are converted at a pause as before, and so are those typed into an empty field, unless they are two whose other reading is no word of the other language, as before.
- A stop after a word that waits for the next one no longer leaves it as typed. A Russian one-letter word typed in the English layout after an English term, `redis b nats`, is decided together with the word after it, and typed without a stop it became `redis и nats`; a second's thought after `b` left `b`. The stop asked about the word once more, and when the word was kept there, the next word no longer decided it. Now it does, as with no stop; a stop still converts a word at once when the word alone decides it.
- A word given back its layout with the conversion hotkey, or by undo, stays as it is when the user goes back into it with Backspace. `ру` after a Russian word became `he`, Pause brought `ру` back, and a full stop typed in place of the space after it made it `he/` again: the Backspace opened the word, and it was judged at the full stop as a word just typed. The word is the user's until its last letter is erased.
- Two or three Russian letters after Russian text are left Russian when they are a word Russian text puts there and their other reading only happens to be a common English word: `войти через маил ру` and `сайт на ру` no longer end in `he`, and `ок ща приду` no longer starts with `of`. The context model asks a new head about such a token, which reads where it stands on its line and how often each reading follows a Russian word in written messages.
- A word of two to five capitals typed in the other layout is converted when its other reading is a word written in capitals: `CCCH` typed in the English layout becomes `СССР`. The context model asks a new head about such a token, alone or after Russian text, which reads how often each reading is spelled in capitals in written text, the currency codes and the capital forms of the Russian dictionary. A pair both of whose readings are written in capitals often enough (`CI` and `СШ`) or whose Cyrillic reading is a common word typed with Caps Lock (`МЫ`, `ТЫ`) is decided as before. On the program's set of such tokens typed both ways, alone and in Russian sentences, in the half that was kept out of training, Russian abbreviations come out right in 315 of 336 cases instead of 261, currency codes in 148 of 176 instead of 116, Latin abbreviations in 520 of 528 instead of 502; the words typed with Caps Lock and the other families come out as before.
- The context model is the 0.73.0 model with those two heads fitted onto it (`context-v3-a87b3715a517`; test v88 sealed before training and passed): every other decision is the 0.73.0 model's. On test v88 it restores 693 of 695 first words typed in the wrong layout and leaves 693 of 695 typed right as they are, as 0.73.0 does; on the developer-chat test (1,125 messages) it types as many messages right as 0.73.0 or more in each of the four typing modes; on the recorded typing of the release barrier (81,460 rows) it converts 41 words right that 0.73.0 left or converted wrong, and breaks none. The prefix model is unchanged.
- For developers: `Shared::subscribe_kept_by_choice` tells of a word left as typed only for a layout picked by hand that the model would have converted; the model is asked only while someone listens. The hints have a trigger for it, `Trigger::KeptByChoice`, and a hint of that trigger repeats (`Hint::repeats`) and has a button «Больше не показывать» of its own (`HINT_NEVER_AGAIN_LABEL`).
- For developers: `EngineCore::word_begun` also takes the application, and after a word of the same layout there it holds for three letters too, whatever their other reading; `EngineCore::left_by_hand` says whether the last word stands as a hotkey of the user's left it. Two recorded traces of the Python engine that judged `там` at a pause after `ну` are removed; the stand's scenes keep the new behaviour.
- For developers: the program is built and checked with Rust 1.100.0 (`packaging/toolchain.sh`). Its Clippy refuses calling a function whose name begins with an underscore and `map(…).unwrap_or_default()`: such functions lost the underscore, and the calls are `map_or_default`. The workspace no longer declares the unused `unicode-normalization` dependency or a `repository` no crate takes.
- For developers: a word waiting for its next word that a stop does not convert is logged as `context_wait_held` (reason `pause_kept_the_word` or `suggestion_not_settled`) instead of `context_wait_cancelled`, and stays waiting; `WaitingContextWord::asked_at_pause` marks it, and later stops ask nothing more.
- For developers: `ks-replay` books the reading a word had on the logged screen as the engine's own unless the log shows that a hotkey of the user's made it. It puts that reading there with the conversion hotkey, which now marks the word as the user's.
- For developers: the context model has a head for a token of two or three Russian letters after text, whose Latin reading is a common word too and whose Cyrillic reading comes right after a Russian word at least four times as often (`common|`, `context_action_features::common_question`): `ру` and `he`, `ща` and `of`. It reads where the token stands on its line, how Russian the word before it reads and how often each reading follows a Cyrillic word, from a new section `after_cyrillic` of `context-short-frequency.json` that `ks-train short --messages --members` counts in the ru.stackoverflow training messages (`ру` 276 times, `he` 15); the section of the short-token head is unchanged. `ks-train select --class common` picks the messages that hold a token of its shape no lexicon knows, and `--class common-opening` those that open with one, which the head's frames type first on a line under another message: a Russian line that opens with such a token under a Russian line (`Ща приду`) stays. `crates/ks-replay/tests/common_readings.rs` types such tokens through the engine and counts them in three groups: held out of the head's training by the recipe (`common_curriculum.held_out`), trained by name (`ру` and `ща`, asked both ways), and seen.
- For developers: two batteries of a user's typing of 02.11–14.11.2026 (25 607 words) join the release barrier, which now replays 26. A verdict of the barrier may take a word out as `intent-unknown`, when the log shows nothing of what the user meant.
- For developers: `TypoCorrector::judge` takes how often the written list counts a form; `judge_counted` is the subtitle list's judgement alone, which the answers of the last Python build still check, and `confirm_in_writing` holds it to written text (`written_candidates`, `written_evidence`, `written_section`, `TypoPolicy::written_min_count` and `written_posterior_ratio`), with the reasons `unwritten` and `contested` and `TypoJudgement::written`. `typo_correction_planned` and `typo_correction_declined` log the written count's order of magnitude and margin (`written_order`, `written_margin`). `ks-train typo-evaluation` measures floors and ratios of the written list (`synthetic_by_written_floor`, `corrections_by_written_floor`) and the subtitle list alone beside them, also on recorded typing. `ks-trace` leaves those two fields out of the typo events it compares with the Python engine's, which had no written list.
- For developers: a typo correction declined for a word erased into is logged with the reason `erased_correction`, the erasing Backspace as `typo_correction_erased` (`typo_correction_erased_unseen` for a run of Backspaces begun within `TYPO_ERASE_UNSEEN_SECONDS` of the correction, `EngineCore::typo_erase_unseen`), and the word typed again as `personal_word_added` with the reason `typed_again_after_erasing`. The engine counts the characters after a typo correction (`EngineCore::after_typo`), keeps the word erased into (`typo_erased`, settled by `settle_erased_typo` at the next word's boundary) and the keys typed since the last automatic correction (`typed_after_correction`, `note_text_key`, `note_backspace`, `forget_text_after_correction`); `undo_across_words` plans the undo with the text after its word as a kept tail (`CorrectionPlan::typed_after`), logged as `undo_across_words`, and `field_shows` checks a field read before it. A plan passes its `kept_tail` to the backend together with the number of characters it erases, which an undo of a typo correction across words needs both of. The recorded trace in which a letter typed after a correction left nothing to undo is removed. `crates/ks-replay/tests/typo_undo.rs` has the scenes of the three changes, and in `crates/ks-replay/tests/integrity.rs` the person also presses the undo hotkey once the next word is begun (about a hundred undos across words in each mode of 600 walks).
- For developers: the context model has a head for a token of two to five capitals, all Latin or all Cyrillic, alone or after Russian text (`upper|`, `context_action_features::upper_question`), asked when a source spells one of its readings in capitals: the case-keeping counts of the Leipzig word lists and of ru.stackoverflow, the ISO 4217 currency codes and the capital forms of the Russian lexicon (`resources/models/context-capitals-frequency.json`, built by `ks-train capitals`). A pair the counts cannot tell apart (`upper_settled`: both readings spelled in capitals at least 32 times in one source within three binary orders of each other, or a Cyrillic reading Russian prose uses at least 8,192 times) is no question of the head. The lone-word, short-message and known-reply heads give up only the tokens the head takes. The recipe fits the head over the frozen base on the engine's questions recorded while messages and sentences with such tokens were typed six ways, with authored frames for the currency codes only; `crates/ks-replay/tests/capitals.rs` types the battery through the engine, half of each family held out of the head's training by hash (`upper_curriculum.held_out`), and its floors hold for a pair that carries the head.
- For developers: sequence protocol 5. In the default mode each focus word is also typed first in a text of its own (the editor opens in the layout of the word's first letter and its first key selects no layout), with three gates of their own (restorations net of corruptions, corruptions, lengths against the baseline pair) and the receipt's restoration floor of the default mode. The report says, for the gated pairs and for the installed pair beside them, on which key the switch into the word's layout came, whether the first word ends right, and the early switches in text typed right: an early correction away from the row's layout is a false switch, one back into it a return. `protocols.json` keeps version 4 and adds version 5 under `versions`; a receipt and a report are checked by the version they name. A correction the engine types names the kind of plan that made it (the backend's injection carries the plan's mode, the replay's editor records it). The sequence report and the receipt's test block are read and written as types.
- For developers: `ks-train promote` runs the program's tests again with the candidate pair installed and the trainer's tests in the tree only, compares the candidate's calibration with the installed pair's before the tests, reads the recorded typing of the release barrier from the tree whatever the tree is named, exports a receipt only of a test of the protocol the tree evaluates by, and stops before the developer-chat test on a profile without first plans.
- For developers: a verdict of the release barrier may say that the same token was converted by hand at another time.
- For developers: `StatusNotifierItem::new` no longer fails when no panel owns `org.kde.StatusNotifierWatcher`: a thread of its own registers the item whenever a watcher takes that name (`NameOwnerChanged`), until `close`, and `StatusNotifierItem::waiting` says why the first registration failed, which the item logs as a warning (`keyswitch.tray`). `crates/ks-linux/tests/e2e_tray.rs` starts its watcher after the item, starts it again, and starts it once more after the item is closed.
- For developers: a seal pins `Cargo.lock` without the versions of the workspace's own packages (`corpus::LOCK_PIN`, `corpus::pinned_digest`), as the Python trainer's seals left the version file out: a seal that pinned the whole file pinned a version every release raises. `ks-train gates` checks every file a receipt pins only for a pair sealed so; the installed pair of corpus v88, whose seal pinned the whole file, is checked by its numbers and evidence, as the pairs the Python trainer sealed are.

## 0.73.0 — 2026-11-13

- Windows and macOS: the word typed first in a window the user moves to is corrected like any other. A system that keeps a layout per window reports that window's layout with the first key pressed there, and KeySwitch took it for a layout the user had picked by hand, which protects the word typed in it from any correction. It notices the move to the window with that same key, and that is what tells the two apart; asked a second time, a moment later, it was told the window had not changed.
- A letter typed just before another window comes to the front by itself (a dialog that opens, a program that finishes starting: no click and no key) is a letter of the window it was typed into. KeySwitch takes a key a moment after it is pressed, and longer after while it types a correction or reads the field, and asked which window is in front only then: the letter became the first letter of the word typed in the new window, and the correction of that word erased a character more than the window had of it, a character of the text before the word. The hook now tells the window each key is on its way to. A key of another window than the one in front is no key of a word there: the word it would have joined is left as typed up to its next space, and the words after it are corrected as before. A correction also erases no key that went to another window, which it did when KeySwitch's own window came to the front over a word just typed.
- KeySwitch is ready to correct in about half the time it took: 0.9 seconds instead of 1.6 on the computer this was measured on. It corrects nothing until it has read its models, and the largest of them, the orthotactic model, waited for the two dictionaries because it asks them whether a word is in the dictionary of its script. It does not ask while it is read, only afterwards, so it is now read beside them, and the two dictionaries are read beside each other instead of one after the other.
- macOS: KeySwitch asks the system which window is in front once for every key instead of twice. A Mac answers that by the list of every window on screen, which took 1.2 milliseconds of the two it spent on each key pressed (seventy windows open, on a 2017 MacBook Pro); the engine asks twice for every key it takes, so it spent about five milliseconds a key on that alone. The engine that falls behind the keys is what leaves a word uncorrected or corrects it a moment late, and this is time it no longer loses.
- Windows, macOS and Wayland: a word, its space, more letters and Enter typed faster than KeySwitch takes the keys are corrected and sent in that order: `ytn ghbdtn` and Enter send `нет привет`. The letters typed after the word are typed again behind the corrected word and come back to the engine as keys just typed, at the end of its queue: behind the Enter that already waited there, though they stand before it in the window. Such a correction was given up, and the words went out as typed unless the Enter then found the whole phrase to correct. The Enter now waits behind the last of those letters, its own key-up behind it. It waits a quarter of a second at most for letters that do not come back, and a letter that comes back later still is not taken for the first letter of the next line.
- The layout-intent model is packaged without its table of fingerprints: `layout_intent_v1.ksm` is 4.7 MB instead of 12.9 MB. The file takes 1.2 MB instead of 6.0 MB of an xz-compressed installer or package and 1.4 MB instead of 7.9 MB of a ZIP archive, and the program holds about 8 MB less memory and reads less at startup. The table gave only the `coverage` number of a prediction, which the trainer's evaluation reports and no decision reads; the weights, calibration, thresholds and version are the same to the byte, and so is every decision (measured on recorded typing: 57,200 words, none changed, with and without Hunspell). The sealed file with the table stays beside its evidence in `model/intent_v1/`, and the release checks compare the packaged file with it byte for byte. `ks-train intent --pack` writes the packaged file; a fit writes both.
- For developers: `EngineCore::observe_group_after` takes the move to another window that `handle_key` has already noticed, instead of looking again for a move that is no longer there to see.
- For developers: `KeyEvent::window` is the window a key was on its way to when the hook saw it, 0 when the hook does not say (a release on X11 and macOS, a recorded trace), and the engine compares it with the window in front (`typed_elsewhere`); `InputBackend::key_window` names that window where the backend names a field of it for the engine, as Windows does. In `crates/ks-replay/tests/integrity.rs` the hook names the window of each key and may be a key or two behind after another window comes to the front, a pause of the person ends when they press a key while its correction is typed (waited out, it stood between an Enter going down and coming up, and the walk took the seconds the Enter was held for seconds it waited), and what the person does while a correction is typed reaches the hook before or after the letters typed again by a throw of the dice.
- For developers: `EngineCore::known_later` answers the orthotactic model's dictionary questions from dictionaries that are not there yet, and `KeySwitchEngine::new` puts them in before it joins the thread that reads the model, which is before anything can ask it a word. `Resources::engine_language_model` no longer holds its lock while it reads a model, so two locales are read at once; two reads of one locale each read it and the first back is the one kept and given to both.
- For developers: in `crates/ks-replay/tests/integrity.rs` an Enter kept back can be let go while its correction is typed, the letters a correction types again can reach the hook late or never, and the engine takes at once what a timer's correction lets go of, as the live loop does.
- For developers: a release no longer makes on the releasing machine the checks the workflow makes, nor the workflow its own a second time. `ks-release --candidate N` checks on the releasing machine only what no other machine can (the engine reports the release commits, and the recorded typing against the last release) and leaves the rest to the workflow run of the candidate's tag, which repeats it on every system; a release on the very commit of a candidate that passed repeats none of them, and the workflow run of its tag publishes the candidate's files, byte for byte the ones that were checked and tried, instead of building others. A release no candidate went before still makes every check on the releasing machine first. Either way the workflow must already have checked the commit the release starts from. A candidate and its release took about five hours of checks for 0.72.0, most of them the same checks made again.
- For developers: `ks-release` says which job of the tag's workflow run failed as soon as it fails, instead of waiting for the jobs beside it, and asks again for an answer `gh` failed to give: one lost network call ended the 0.71.1 release after its tag was pushed.
- For developers: `ks-release` moves entries written under Unreleased after a candidate closed the section into that section, and a release keeps the date its candidate gave the section. The entries used to stay under Unreleased without a word, and a release on a later day re-dated the section, which made a new commit nothing had checked.
- For developers: the first job of a workflow run, `plan` (`packaging/ci-plan.sh`), decides what the run does: check and build everything, publish the files of a candidate that passed on the same commit, or stand aside for the run of a release tag on the branch's head commit (a release push used to start two runs of the same jobs, which waited for each other's runners). The jobs that publish now wait for a job that runs only when every check passed; a check that was skipped used to count as no failure.
- For developers: on a tag it checks and builds whole, the workflow runs every test of the engine, the trainer and LogCourier on the stable compiler (`packaging/stable-tests.sh`), which only the releasing machine did before; the measure of coverage runs them on a nightly compiler with counters in the code.
- For developers: the workflow builds and checks the program with the stable compiler of the version written in `packaging/toolchain.sh`, 1.99.1, the one 0.72.0 was built with, instead of whatever `stable` names on the day of a run. Rust 1.100.0 came out between the release and the next run, and four jobs failed on code nobody had changed; a release built that evening would have gone out from another compiler than its candidate.
- For developers: the measure of coverage on Linux runs in eight parts instead of four, which took a runner up to half an hour each, and the tests of the trainer in a job of their own, so that a run of the workflow is not as long as its longest job was. `cargo-llvm-cov` is installed from its author's archive, checked against a digest, instead of being built in each of six jobs, and the coverage gate is built without optimisation.
## 0.72.0 — 2026-11-12

- A correction that waits for a field read a moment late (an Electron editor, a browser) is given up as soon as anything but letters of the next word is typed: a bracket, a second space, a word that was finished and kept, a Backspace. It was made all the same and counted the keys after its word by the letters alone, so it deleted too few characters and typed over the wrong ones: `gthtl (j`, with the correction of `gthtl` still waiting when `(j` was typed, became `gперед о` instead of `перед (о`. A correction that is about to run always gave way to such a key; one that waited for its field did not.
- Windows, macOS and Wayland: an Enter or Tab pressed right after a word waits together with that word's correction for a field that shows its text a moment late, and goes to the window after the correction. The Enter used to be dropped at once and the wait with it: `ytn` and Enter in such a field left the word as typed and the message unsent, and the second Enter sent `ytn`.
- Windows, macOS and Wayland: an Enter or Tab that KeySwitch keeps back for a correction is always passed on or let go. One that no part of the program answered kept every key typed after it held until KeySwitch was restarted: it happened when the rule window took the keyboard at that very moment, and at every press when a hotkey was set to Tab or Enter alone. Such a hotkey is no longer kept back, and an Enter the engine does not take as an action goes on to its window.
- Windows, macOS and Wayland: an Enter or Tab goes on to its window when the correction before it cannot be made and KeySwitch has typed nothing: the field gave no answer, did not show the word within the wait, or the word holds a key that cannot be typed again. The key used to be dropped, so the first Enter did nothing and the second one sent the text uncorrected all the same. An Enter is still dropped when a correction failed after it began to type, when the hook lost keys, and when another window came to the front.
- Windows, macOS and Wayland: an Enter pressed while the correction of an earlier word still waits for its field is answered as soon as that wait ends: the word is corrected and the Enter follows, or the Enter goes on with the text as it stands. An Enter kept back is no longer counted as a key typed after the word, and a wait that is given up answers the Enter it left waiting.
- Windows, macOS and Wayland: a word, its space and Enter typed faster than KeySwitch takes the keys are corrected and sent in that order: `ytn`, a space and Enter send `нет`. The Enter kept back, already waiting its turn, was taken for a key typed after the word and stopped the correction, and the word was sent as typed. With letters typed between the space and the Enter the word still stays as typed.
- Windows, macOS and Wayland: the first word typed after an Enter or Tab that KeySwitch kept back and passed on is corrected like any other. After a key the program does not follow (F5) or a caret move before that Enter, the word was left as typed.
- Windows, macOS and Wayland: Enter and Tab are kept back only when a key was pressed since the last one of them. With no key pressed there is nothing to correct before them, so they reach the window as they are pressed and repeat while held: an Enter after an Enter, a Tab after a Tab, either of them after a click. Every Enter and Tab used to wait for its key to come up: a held one came once, after it was let go, and one held for two seconds did not come at all. An Enter after a word still waits for that word's correction and comes once.
- Windows, macOS and Wayland: a program in the list of exclusions has its Enter and Tab as its own. They were kept back there too: the program got them only once every key had come up, typed by KeySwitch, and a held Tab or Enter came once. The first Enter or Tab after such a program comes to the front may still be typed by KeySwitch, at once and as a single press: the program in front is learned from the keys pressed in it.
- Windows, macOS and Wayland: a switch planned on the first letters of a word is checked against the whole word before the Enter that ends it, as it is before any other key. Typed without a gap up to the Enter in a field that cannot be read, the word could have its last letters deleted and its first ones typed over them.
- Linux on X11: an Enter pressed while the rule prompt is shown ends the word, as any other Enter does there (X11 cannot keep a key from the window, so the window has had that Enter too). The word before it was kept as the word in progress, and the next word typed was converted together with it: `Djn`, Pause twice, Enter and a word of six letters had the next Pause delete nine characters on a line that held six.
- An engine that fails in the middle of a correction lets go of the keys held for that correction. Nothing else did, and with every key held the engine heard of none again: the keyboard stayed held until KeySwitch was restarted.
- Windows: a key let go at the very moment KeySwitch types it again after a correction no longer overtakes its own press. The key-up went to the window first and the press after it, so a Ctrl or a Shift pressed while a correction was being typed could stay down, and the next letters worked as shortcuts or came out as capitals until that key was pressed again. This came with the fix of 0.71.2 for the Ctrl key-up of a layout switch, which still passes at once.
- Windows: a key pressed in the instant a correction begins is waited for, a few milliseconds at most, before the correction counts what to delete. Such a key had passed the hook's check and was not yet in the engine's queue: it reached the window uncounted, and the correction left the first letter of the word in place and deleted that key's character instead. A correction is also not typed while Ctrl, Alt or Win is down, where its Backspaces and letters would have been shortcuts; the text stays as typed.
- Windows: keys held back during a correction that the system then refuses to take are offered again for a quarter of a second. If it still refuses, the text keys are given up with a line in the journal, and the key-ups of keys that are down are typed as soon as the system takes input again, so no modifier stays down. Before, the keys it had not taken stayed in the queue and were typed at the end of the next correction, minutes later and into whatever window that was.
- Windows: nothing keeps the keyboard held for longer than ten seconds. An Enter or Tab kept back that the engine never answers, and keys held for a correction that never ends, are let go at the next key pressed after that time: the Enter is dropped, the held keys are typed in order.
- Windows: Pause, Num Lock and the right Shift pressed while a correction is typed are typed again as themselves. A key held back was typed again by its scan code, and for these three the code Windows reports names another key or none: the second press of a double Pause that fell into the first conversion switched Num Lock and offered no rule, and a right Shift or a Num Lock pressed or let go at that moment did not reach the window. Checked on Windows 10 by sending each key both ways and reading what a keyboard hook was told.
- Windows: a layout asked for right after a correction waits until the window has read what the correction typed. A layout request reaches a window before the keys still waiting in its queue, so a third Pause pressed right after a conversion switched the layout under the word typed again, and `ghbdtn` came out as `ghивет`. It showed on Windows 10 in a candidate of this version: until then such presses, held back while a correction was typed, came back as Num Lock and never reached the program.
- Windows: a correction given up because another window came to the front no longer switches the layout of that window first.
- Windows: a slash of the numeric keypad that a correction types again is typed as that key and stays a slash. It was typed as the main slash key, which gives a full stop in the Russian layout, so a slash typed with the keypad inside or right after a converted word could come out as a full stop.
- Windows: a word with a key that came without a scan code is left as typed, and an Enter after it goes on. With «Ввод от других программ» (input from other programs) on, a program that types by virtual key codes alone had its word deleted and nothing typed in its place.
- KeySwitch is ready sooner after it starts: until its models are read it corrects nothing, and they are now read side by side instead of one after another. On a desktop computer the engine was built in about 1.3 seconds instead of 2.2 without the Hunspell dictionaries, and in about 2.1 instead of 3.3 with them. The models and the order they are bound in are the same.
- For developers: `crates/ks-replay/tests/integrity.rs` types sentences in two languages on a model of a desktop where every key reaches the window at once and the engine may be several keys behind, with rollover typing, keys pressed while a correction is typed, Enter and Tab kept back, clicks, pasted text, a field read late, a password field and a failing window. The window remembers which key typed each character, and every correction is checked as it lands: it may delete only the keys it types again. The entries above about a correction that waits, an Enter or Tab kept back and an engine that fails are what it found and what a review of the Windows hook found beside it; each has a scene of its own in that file.
- The last word can be converted with a lone tap of a modifier: the setting «Преобразовать последнее слово одной клавишей» (convert the last word with a single key) on the Hotkeys page takes the left or right Shift or Ctrl, off by default. A press and release of that key with no other key, click or wheel turn between them, within half a second, does what the conversion hotkey (Pause, Control+Option+K on macOS) does: the word is converted, with nothing to convert the layout switches, and a second tap right after the first offers a switching rule for the word. Shift with a letter and Ctrl+C convert nothing, and the key itself reaches the program as usual. A hotkey of Ctrl alone never fired, and the settings window refuses one; for the conversion hotkey it now also says where a single key can be chosen. One key cannot both switch the layout and convert: the settings window refuses a key the other setting has, and a settings file that names one key in both keeps it for the layout switch.
- Windows: a correction types the Shift of its capitals as a keyboard does, by the scan code of the left Shift, instead of a bare Shift with no key behind it, and leaves alone a Shift the user still holds: a capital takes that Shift as it is, and a small letter has that very key let go for its moment and pressed again after it. Before, KeySwitch pressed and let go a Shift of its own around each capital even while the user held one, and that let the held Shift go for the window.
- macOS: KeySwitch updates itself, as on Windows. The Updates page has the automatic check and the automatic install (both on by default), «Проверить сейчас» and «Установить сейчас», and a notice tells of a new version. The archive for the Mac's own processor is downloaded and checked by its size and SHA-256, unpacked beside the application, and installed only if it is signed by the same developer as the running program, names the expected version and starts; it then takes the place of the old bundle, so the Accessibility permission stays. A helper started from the old bundle starts the new version and waits for it to run; if it does not, the old version comes back and starts, and that version is not installed by itself again. When the folder of the application cannot be written by the user (another user installed it, an account without administrator rights), macOS asks for an administrator's password: root checks a copy of the new version it keeps where the user cannot write and moves that copy into place, and an automatic check then only tells of the new version until «Установить сейчас» is pressed. A copy macOS runs from a temporary place (App Translocation) or from a disk image says to move the application to Applications first.
- Linux and macOS: the update check reads where a response really came from. `curl` writes the headers of every response it receives, and the address a redirect led to is checked as on Windows; before, the address asked for was taken for the address the file came from.
- For developers: CI fails a tag whose macOS bundle cannot be notarized for want of the signing identity or the notary key; it used to skip the notarization.
- Windows: a correction no longer holds back the key-up of Ctrl that Windows sends to a window whose layout it switches, since that Ctrl was never pressed; held, the key-up reached the window only after the correction's keys, and in a TeamViewer window the capitals of the correction (`КГИ` becoming `RUB`) opened the command palette of the editor on the controlled computer and the first letter was lost. A key the user presses while a correction is typed is still held and typed after it.
- Windows: the diagnostics of the About page show the models the program works with. While the program ran they always read «Загрузка языковых моделей…», with the models marked unavailable, whatever the refresh button did: the page asked the engine's state, which its worker holds for as long as it runs. The engine now keeps what it has of its models with its handle.

## 0.71.2 — 2026-11-10

- A short word typed in the wrong layout before a word typed after a layout picked by hand is converted with that word, as when the program converts the next word itself: `olegius888 ? z `, the Russian layout picked, `ожидал,` typed, and `z` becomes `я`; `github ? f `, then `ожидал` the same way, and `f` becomes `а`. The word right after a layout picked by hand is not analysed, and the words before it lost their chance with it: a word left waiting for its neighbour was dropped, and a word kept at its space was never asked again. Now the model decides them with the picked word after them. The picked word stays as typed and the picked layout stays; Pause right after and the undo hotkey give the text back as it was typed. On 420 such phrases (eight letters, seven signs, three words), 96 came out right and 420 do now; on 1,485 phrases with English typed on purpose before a Russian word picked by hand, the same 1,470 stay as before; of the 57,200 words of recorded real typing none comes out different.
- A hotkey that can never fire is no longer stored without a word. A hotkey needs a key besides Ctrl, Alt, Shift and Super, and the key has to be one the keyboard has: `Ctrl`, `Ctrl+Alt` and `Левый Ctrl` typed into «Преобразовать последнее слово» were stored as they were and did nothing. The settings window now says what is wrong (no key, more keys than one, a key it does not know), and the field takes back what it had: under the row on Linux, in a message on Windows and macOS.
- Windows and macOS: the function keys work in a hotkey by their names, `F9` or `Ctrl+F12` (F1 to F24 on Windows, F1 to F20 on macOS). The program knew them only as `VK_78` and the like, so a hotkey spelled `F9` never fired; Linux had the names already.
- The title of the settings window names the version running: «KeySwitch 0.71.2» instead of «KeySwitch», on Windows, Linux and macOS, so the window, the taskbar and a screenshot say which version it is. On Linux the header bar of the window shows it too; it showed no title before.
- The flags of the tray icon are wider than tall, as flags are, and no longer squares: 16 by 11 pixels at the usual scale, centred in the icon, with a thin edge that keeps the white of the Russian flag visible on a light taskbar. On Windows the stripes and the stars of the American flag fall on whole pixels of the icon at every scale of the screen (they blurred into pink at 100 % and 125 %), and the slash across a switched-off flag has a dark rim, so it shows on the white band too. On Linux the two pictures are drawn on the same 16-pixel grid.
- Linux on X11: the word being typed is no longer forgotten when a program moves the keyboard between its window and a child of that window. A GTK 4 window in Cinnamon does so after a layout switch, and the program took it for a move to another window: on Linux Mint 22.3 a second Pause right after a word was converted switched the layout instead of offering a rule, in 4 of 8 runs of the package test, and in none of 8 now.

## 0.71.1 — 2026-11-10

- A word after a hyphen is decided as a word of its own when the field can be read, as it can in most windows: `proxy-ghbkj;tybt` becomes `proxy-приложение`, not `зкщчн-приложение`. The model was asked about the part before the hyphen in a field that already showed the whole token, the read was refused as a changed field, the part had no answer, and the whole token converted. Of 500 authored terms joined by a hyphen to a Russian word, all typed in the English layout, 325 came out wrong and 8 do now. Only a part before the hyphen typed in the English layout can keep its layout this way: an English term typed all in the Russian layout still converts whole, `црз-куппук` is `whp-regger`, not `црз-regger`.
- A layout picked by hand protects the word it was picked for up to a hyphen: picked English for `frontend` and gone on to `-магазин` without switching back, `frontend-vfufpby` becomes `frontend-магазин`. The whole token used to stay as typed (300 of 300 such authored tokens). Words joined by a hyphen and typed right in the picked layout (`built-in`, `что-то`) stay as typed, as before: all 295 such authored tokens.
- Linux Mint (Cinnamon on X11): the layout is switched through Cinnamon (`org.Cinnamon.ActivateInputSourceIndex`), and a correction is typed once Cinnamon has switched it. Cinnamon keeps the layout group itself and put back at once any group another program locked, so on Linux Mint 22.3 a corrected word was typed half in the old layout (`ghbdtn vbh` became `ghbdtn vbи`), the layout stayed English, and that switch back counted as a layout picked by hand.
- The test field of the settings window no longer asks to pick EN first: it says to type `ghbdtn` if the layout is EN and `руддщ` if it is RU, and that the word right after a layout switched by hand is kept as typed. The program keeps that word on purpose, so whoever followed the old hint saw the field do nothing.
- Windows: the letters of the tray icon are Segoe UI Semibold instead of Bold, in a box narrower than the badge, so that `RU` no longer touches its sides.
- Windows: the error of a layout switch the window did not take names its program: «Приложение notepad не подтвердило смену раскладки».
- For developers: CI measures the Linux coverage in four jobs at once instead of one, and the files of a tag are published only after the coverage jobs themselves have passed, not only the gate that joins their reports.

## 0.71.0 — 2026-11-09

- One-time hints about what the program can do: above the caret right after a correction, near the tray icon, and on the pages of the settings window. Each shows once, one at a time, at most three a day and ten minutes apart, never while a word is being typed and never taking the keyboard from the field. Each has «Понятно» (got it) and «Больше не показывать подсказки» (no more hints), and the setting «Показывать подсказки о возможностях» (show hints about features) turns them off. Near the tray icon on Linux they are system notifications. Whoever updates sees them too, and the hints do not change how a word is decided.
- GNOME on Wayland: the shell extension gives the keyboard back to the field in the same pass when a hint window appears, and keeps the hint above it; the updated extension is loaded at the next login.
- For developers: the settings, the history, the rules and the personal words are read and written through typed records, with the same bytes in the files.
- A word typed in the wrong layout whose last letter sits on a key that is a sign in that layout is converted on its own: `nehybhf[` is `турнирах`, `cntgtym.` is `степенью`. Such a word used to wait for the next word to bring it along, so typed alone or last it stayed as typed. Of the 33,112 words of six letters or more in the Russian frequency list, 40 stayed in the wrong layout and none do now; 29,346 English words followed by a sign stay as they were.
- A slip in a word typed in the wrong layout is corrected together with the layout also when the early switch converted the word while it was being typed, as most such words are: `gcb[jkujbb` is `психологии`.
- A selection hotkey that could not do its work says why in a notification (nothing selected, several lines, characters no layout has, a field that cannot be changed). It used to say so only on the status line of the settings window, and looked as if the hotkey did not work.
- Windows: the first selection hotkey in a window of Chrome, Edge or an Electron program works. Such a window builds its accessibility tree the first time it is asked, and until then the hotkey found no field in it and did nothing.

## 0.70.0 — 2026-11-08

- KeySwitch is written in Rust: no Python is left in the program, its packages or its tools. It decides every word as 0.66.2 does: the models and word lists are the same files byte for byte, the recorded real typing (57 200 words over 24 recordings) comes out the same word for word, with the Hunspell dictionaries and without them, and the 892 recorded runs of the old engine's tests replay against the new one in CI (850 compared entry by entry, 0 differ; 2 do not run and 40 are left out where those tests replaced parts of the engine).
- The packages are smaller: the Windows installer is 19.5 MB instead of 31.8 MB on x64, 19.4 MB instead of 30.9 MB on Arm and 19.4 MB instead of 30.2 MB on x86; the portable archives about 23 MB instead of 40-42 MB; the Debian package 20.4 MB instead of 26.6 MB; the Mac archives 22.9 MB instead of 37.4 MB (Intel) and 37.0 MB (Apple silicon).
- It takes much less memory. On Windows the program commits 59 MB right after start instead of 264 MB in 0.66.2, its working set peaks at 71 MB instead of 415 MB, and it is ready to switch 3 seconds after start instead of 17 (Windows 11 x64 in one virtual machine, both versions alike). On Linux, started hidden on a private X server, its private memory is 119 MB instead of 333 MB in 0.66.2 and its resident size 246 MB instead of 488 MB (602 MB at the peak while 0.66.2 loads its models). On a Mac its physical footprint while typing is 61 MB instead of 216 MB (0.66.1 run from its sources, since the packaged 0.66.1 did not start).
- An update installs over 0.66.x and keeps the settings, the rules, the history and the personal words; both versions read the same files, so going back to 0.66.2 keeps them too. On Windows the update removes the files of the Python build from the program folder.
- Windows: the settings window, the tray icon and the rule dialogs are drawn with the system's own controls instead of Tk.
- Windows: the letters of the tray icon fill it and stay sharp at every display scale: at 16 pixels they are 8 pixels tall and 13 wide, at 40 pixels 20 tall and 35 wide. The icon is drawn at the size the notification area shows it on its monitor, from 16 pixels at 100% to 40 at 250%, and drawn again when the scale changes; the badge takes the whole icon, as the flags do. With automatic switching off, the badge is grey with dimmed letters instead of a white slash across them, which made «EN» read «EKI» at the small sizes; a flag keeps its slash. It used to be shrunk from one 64-pixel picture with a 27-pixel font, which left the two letters small and blurred them at every size but 16 pixels; 0.66.2 drew them the same way.
- Windows: «Переключить на русский (RU)» and «Переключить на английский (EN)» in the tray menu switch the layout of the window last worked in and give that window the keyboard back. The menu takes the front from that window, and the layout used to be switched in KeySwitch's own hidden window instead: with one layout for all windows, as Windows has it by default, the program being typed in took the new layout only once it was clicked again; with «Let me use a different input method for each app window» it kept the old one, or KeySwitch reported «Приложение не подтвердило смену раскладки». While the taskbar is in front, KeySwitch also keeps the layout of the window last worked in, so in that mode the menu offers the switch that window needs, not the one the taskbar's own layout would. 0.66.2 had the same fault.
- macOS: a correction is shown in Notification Center; the updates page says that an update is installed by hand from the release page, as it always was on a Mac; a login item written by an earlier version still starts the program.
- Linux: the rows of the program picker answer a click; in 0.66.2 they did nothing.
- Linux: the settings window no longer echoes a setting changed twice in quick succession (two fast clicks on «Включено», or a change from the tray while the window is open) back and forth with the engine, which rewrote config.json without end and could stop the window answering; it shows the setting as it stands.
- The layout can be switched with a lone tap of a modifier, as in Punto Switcher and Caramba: the setting «Переключать раскладку одной клавишей» (switch the layout with a single key) on the Hotkeys page takes the left or right Shift or Ctrl, off by default. A press and release of that key with no other key, click or wheel turn between them, within half a second, switches EN ⇄ RU and keeps the next word as typed, as any manual switch does; Shift with a letter, Ctrl+C and the system's own Alt+Shift, Ctrl+Shift or both Shifts do not. The README now says which keys switch the layout.
- macOS: the manual conversion and the double press that offers a rule are on Control+Option+K. They were on Pause, which a Mac keyboard does not have, so neither worked; a setting that still holds Pause takes the new key once, and a key chosen by hand stays.
- macOS: a first start without the Accessibility permission carries on once KeySwitch is turned on in System Settings, as the README says, instead of waiting for ever. The program waited on a main thread that slept, and macOS keeps a process's answer of `AXIsProcessTrusted` until the main run loop delivers the notification that the list of permitted programs changed, so the answer stayed «no» until the program was started again; 0.66.2 did the same. The menu bar item now comes up at once, with a menu that says the program waits for access to the keyboard, opens the Accessibility pane and quits; the permission is asked again once a second from AppKit's run loop, and the engine starts in the same process within a second of the grant.
- A word typed in a third layout, neither English nor Russian, is left as typed instead of being dropped with an error, and an error nobody foresaw no longer stops the program: the word being typed is forgotten and typing goes on.
- Every package carries the licences of the components it is built from, checked against the lockfile; the Debian package and the Mac archives now carry the notice of the Onboard word lists (GPL-3.0 or later) too.
- For developers: models are trained, checked and released with `ks-train` and `ks-release` (see `docs/model-cycle.md`), which rebuild every model in the repository byte for byte; every line and branch of the program and the tools runs in the tests, and CI refuses a release otherwise.

## 0.66.2 — 2026-11-05

- macOS: the program from the published archive starts. `packaging/build-macos.sh` left out `keyswitch.windows_ui_model`, which the settings window imports on every platform, and did not carry Tk, so every archive so far crashed at start: `--diagnose`, the only thing the build ran, stops short of those imports, and the checks on a Mac ran from the sources. The build keeps the module and the Tk plugin, and CI and the release workflow open and close the window of the packaged program on both architectures.
- macOS: autostart works. A compiled program reports a `python3` beside it that does not exist, so the launch agent named that file with `-m keyswitch` and never started. The entry point of the build names its own binary, and the build's window check fails if the agent's program is missing.

## 0.66.1 — 2026-11-04

- Publish everything since 0.65.0. The 0.66.0 section below was tagged, but its release job produced no installer for
  Windows on Arm: the check of the installed program did not finish there, twice, while it takes half a minute on x64
  and on x86, and did on Arm with 0.65.0. The executable now ends its process itself once the program has finished,
  without finalising the interpreter around the engine's loader, and every wait of the check is bounded and names what
  it waited for. Windows on Arm is built and checked before a release as well.
- The packages are smaller. The Windows x64 installer is 31.9 MB instead of 36.8 MB in 0.65.0, its ZIP 41.9 MB instead of
  52.1 MB and the installed program 90 MB instead of 115 MB; on Arm 30.9 MB and 40.9 MB instead of 33.8 MB and 46.0 MB,
  on x86 30.2 MB and 39.6 MB instead of 34.0 MB and 48.7 MB; the Debian package 26.5 MB instead of 29.6 MB. KeySwitch's own
  code stays Python bytecode instead of being compiled to C, which makes the Windows executable 16 MB smaller and the
  engine build no slower (measured on Linux); docstrings are left out, and the Windows builds carry only the image
  formats the tray icon uses.
- On Windows the program's private memory right after start is about 230 MB instead of about 325 MB in 0.65.0, and it
  commits about 250 MB instead of 350 MB (the built x64 executables in one virtual machine).

## 0.66.0 — unpublished, 2026-11-04

These changes were tagged but did not produce a published release. 0.66.1 publishes them.

- KeySwitch takes about 120 MB less memory: the letter-sequence tables of the spelling model, about a million entries,
  are kept in two compact arrays instead of a million separate objects, and on Linux the memory freed while the models
  load is handed back to the system. After start the engine holds about 300 MB instead of 420 MB (measured on Linux),
  and every decision is the same as before.
- Windows: the settings window and the tray icon appear right after start, while the language models load in the
  background. Until they are loaded the window and its diagnostics say «Загрузка языковых моделей…», and switching
  starts as soon as they are.
- The pair is `context-v3-48a863e75bb6` (artifact SHA-256
  `9a3486e87873a3e74fc6d27f80111deff945d0986ba6eb8dd55c632cef7b5ace`) with the prefix model `prefix-v2-bf3dc28f8567`,
  the pair of 0.65.0 byte for byte, sealed again for the changed engine. On the recorded real typing the new engine
  decides every word as 0.65.0 does; on sealed test v85, read once, it restores 746 and 747 of 751 rows typed in the
  wrong layout with the early switch off, against 739 and 743 for the baseline pair, and spoils no correct row (the
  baseline pair one in each profile).

## 0.65.0 — 2026-11-03

- Typo correction: a Russian word of five letters and more with one slip in it (two letters swapped, a letter left
  out or typed in excess, a neighbouring key hit) is corrected at its boundary when a single correction clearly wins: `нромально` becomes
  `нормально`. The word lists are counted (OpenSubtitles and ru.stackoverflow), and a word either layout knows is left
  alone. It is on by default; English words are corrected only with the setting turned on. `Ctrl+Alt+Z` takes a
  correction back, and a word left as typed twice, or whose correction was taken back, is the user's own from then on;
  that personal dictionary stores salted hashes, never the words. A word typed right after switching the layout by
  hand keeps that layout and still gets its slip fixed.
- Two capitals at the start of a word are fixed: `ПРивет` becomes `Привет`, `HEllo` becomes `Hello`. Abbreviations,
  words in capitals, CamelCase names and words typed under Caps Lock are left as typed. On by default.
- Commands on the selected text, as in Punto Switcher: `Shift+Pause` types the selection in the other layout and
  switches to it (in a selection in two alphabets only the words of the rarer one), `Alt+Pause` changes its case in a
  cycle, `Alt+Scroll Lock` transliterates Cyrillic (ICAO Doc 9303) and back; on macOS `Control+Option+L`, `U` and `T`.
  The result is selected again, so a command can be repeated, and the clipboard is given back as it was.
- The system theme follows the dark mode of Windows and macOS.
- `Ctrl+Alt+Z` takes the last correction back also after spaces typed after it.
- Settings window: a layout switched by hand in the test field protects the word as elsewhere, and the manual-layout
  setting is shown once.
- Windows: in Notepad of Windows 11, which loses characters typed over a selection, the result of a selection command
  is pasted and the clipboard given back; the keys of a correction wait 50 ms after a layout switch, as the field's text
  service takes the new layout; a key KeySwitch keeps from the window while Alt or Win is held (`Alt+Pause`) is
  followed by a key that types nothing, so the window opens no menu bar and no Start menu on the release.
- A Russian word of one letter typed in the English layout after Russian text is corrected: `и d документ` becomes
  `и в документ`. When the model is sure at the letter's space the letter is converted there; otherwise it waits for
  the next word and is decided beside it. A Latin letter named after Russian text stays (`язык C`, `витамин D`).
- A command-line flag is decided as a flag: `git -v` no longer becomes `git -м`, and `-цфеср` typed with the Russian
  layout on becomes `-watch`.
- Digits with `ю` typed in the Russian layout become digits with a dot: `пункт 2ю` becomes `пункт 2.`, `версии 5ю2`
  becomes `версии 5.2`. Only the sign is replaced and the Russian layout stays on. `5б` is left as written.
- A Russian message begun with a quotation mark in the English layout is corrected from its first word: `@Z сейчас не
  могу` becomes `"Я сейчас не могу`. `@media`, `@property` and a mention are left as written.
- A short reply typed in the English layout and sent with Enter is corrected before it is sent: `jr` becomes `ок` in
  Telegram, also when a space was typed before Enter. `ok`, `ha`, `no` stay as written.
- Pause with nothing to convert switches the layout and no longer holds the next word from correction.
- A short word at a pause in typing waits for the word's end where its two letters begin many words of their own
  language: `ша` of `шаблоне` no longer becomes `if` while the word is still being typed.
- Settings window: a setting's title wraps beside its control instead of being cut; About names macOS as well.
- The product page is published on GitHub Pages together with the APT repository.
- The pair is `context-v3-48a863e75bb6` (artifact SHA-256
  `9a3486e87873a3e74fc6d27f80111deff945d0986ba6eb8dd55c632cef7b5ace`) with the prefix model `prefix-v2-bf3dc28f8567`:
  five new parts of the model on the pair of 0.64. On the recorded real typing it fixes 24 words and breaks none against
  0.64.1. The sealed test is larger from this release: up to 512 documents per language (protocol version 4). On sealed
  test v84, read once, it restores 720 and 721 of 727 rows typed in the wrong layout with the early switch off, against
  713 and 716 for the baseline pair, and spoils no correct row.

## 0.64.1 — 2026-10-30

- Windows: KeySwitch no longer forgets the word being typed when the system reports input its keyboard and mouse hooks
  did not get. 0.64.0 let go of the word, the text before it and the last correction each time, and on a laptop such
  input came often while typing, in every program: words in the middle of a sentence were left uncorrected, Pause
  found no word to convert and only switched the layout, and the word after it was then left as typed. The log still
  names, once, a program whose input reaches no hook, and only when the system's last input time moved on several times
  with no event reaching the hooks, as it does when keys typed into such a program pass them; a single input between
  keys the hooks got is no longer taken for one.
- The pair is `context-v3-b380007b5e3e` (artifact SHA-256
  `9171b93828a9af029c22370a8d5e1e99ea15084d2ce77eb1feb87f40741d21ce`) with the prefix model `prefix-v2-bf3dc28f8567`,
  the pair of 0.64.0 byte for byte, sealed again for the changed engine. On the recorded real typing the new engine
  breaks no word; on sealed test v80, read once, it restores all 174 rows typed in the wrong layout with the early switch
  off in both profiles, against 173 for the baseline pair, and spoils no correct row (the baseline pair one).

## 0.64.0 — 2026-10-29

- Wayland: KeySwitch now corrects layouts in GNOME Shell, KDE Plasma 6 and sway sessions, where a program sees
  no keys of other windows. A separate input process takes the keyboards at the kernel level (`EVIOCGRAB`) and passes
  every key on through a virtual keyboard (`/dev/uinput`), which also types the corrections; Enter and Tab are held back
  until the word is corrected, as on Windows. The layout and the active window come from the desktop: a GNOME Shell
  extension installed with the package (it takes effect after the next login), the `org.kde.keyboard` service and a
  KWin script, or sway's IPC. The access to the keyboards is not granted on installation: an administrator enables it
  once with `sudo keyswitch --enable-wayland-input`, which installs a udev rule giving the user of the active session
  read and write access to `/dev/uinput`, keyboards, mice and touchpads. Any program of that user can then read every
  key, passwords included, and type keys of its own, as on X11 and Windows; `sudo keyswitch --disable-wayland-input`
  takes the access away at once. The grab is released on the lock screen. If the main process hangs, keys go
  through after 0.25 seconds and none is lost; an input process that crashes is started again. A password field is
  left alone in GNOME also when it is the Shell's own prompt or an application field AT-SPI does not answer for in time.
  Verified end to end in a VM with GNOME 50, Plasma 6.6 and sway 1.11, from source and from the package.
- A word decided a moment after the keys that follow it reached the window is no longer refused as typed into a changed
  field: with field reading on, `e 'njuj ` typed fast kept its `e`. The text the field shows after the word is accepted
  when it is the keys typed after it.
- The rule prompt of a double Pause goes under the caret when there is no room above it and stays on the monitor.
- Windows: the keyboard hook answers each key in a few milliseconds also while the computer is busy. Its short system
  calls (the window in front, its layout, the character of a key) no longer give up Python's interpreter lock and wait
  for it again after each call; with the decision of a word running at the same time, every such wait held the key, and
  with it every key of the system, up to tens of milliseconds, and the whole answer up to a second and more on a loaded
  machine. A hook that keeps the keys that long loses some of them: Windows 11 then passes keys typed meanwhile to the
  window without the hook, and KeySwitch decided words it had not seen in full. In a Windows 11 VM with every core busy
  the slowest answer fell from up to 1.8 seconds to under 30 milliseconds. The first line of the log names the system's
  build.
- Windows: when the processor is so busy that the keyboard hook gets a key 0.28 seconds or more after it was pressed,
  KeySwitch lets go of the word being typed instead of correcting it. Windows 10 and 11 pass every key that waits about
  0.3 seconds for the hook to the window without it, so the word on the screen is no longer the one KeySwitch saw, and a
  correction would delete the wrong letters. In a Windows 11 VM with every core busy each of the 23 keys that passed the
  hook followed such a late key. The log records it as `hook_gap`.
- Windows: the log names, once per program, a program that keeps the keys typed into it away from KeySwitch
  (`input_unseen`). A program in front that reads the keyboard as raw input and has a keyboard hook of its own makes
  Windows call no keyboard hook at all, so KeySwitch neither corrects nor answers its hotkeys there; the text is left
  as typed. Reading raw input alone does not do it.
  KeySwitch notices it when the system's last input time moves on with no key or pointer event reaching its hooks.
- The log tells an early switch that gives way to the space typed right after it (`early_switch_dropped`) from a
  correction that is given up, and names the kind of key that kept the keys typed after a word from being typed again
  (`unsafe_key`: a space, a modifier, Backspace, an arrow key, a shortcut). Such early switches had read as lost
  corrections, though the word was corrected at its space a moment later.
- A short Russian word right after Latin text is corrected with the rest of the Russian text after it when the change
  back to Russian was forgotten: `seek() , f там` became `seek() , а там` only where Hunspell is missing, and `TSet - z
  использовал`, `(b наверное` kept their first word wherever it is installed. Hunspell knows `f` and `z` as English
  words, the word was kept at its space, and a word kept in the middle of a line was not taken along when the words
  after it converted. A new part of the model, the resume head, answers that question once the next word converts, and
  the engine takes such a word along also in the middle of a line when the model converts it; every other kept word is
  still taken along only at the start of a line.
- The pair is `context-v3-b380007b5e3e` (artifact SHA-256
  `9171b93828a9af029c22370a8d5e1e99ea15084d2ce77eb1feb87f40741d21ce`) with the prefix model `prefix-v2-bf3dc28f8567`:
  the pair of 0.63.0 with the resume head fitted onto it. On the recorded real typing it breaks no word and fixes one;
  on sealed test v79, read once, it restores 176 and 176 of the 178 rows typed in the wrong layout with the early
  switch off, against 173 and 174 for the baseline pair, and spoils no correct row (the baseline pair two); on the
  developer-chat test it restores 12 more messages typed with the change back to Russian forgotten and loses none.
  In training, every part of the model with an epoch of its own now reads the frames captured for it; the part for a
  letter before an operator sign, added in 0.63.0, had been fitted on the frames other parts held.

## 0.63.0 — 2026-10-26

- A Latin variable of one letter typed in the Russian layout after a Russian word is asked about again when an operator
  sign follows it, and converted when the model is sure: typed in the Russian layout, `пусть y = x` was left
  `пусть н = ч` and `берём n + 1` was left `берём т + 1`. The letter was decided at its own space, where a variable and
  a letter of chat (`да я про то ч`) look alike, and was never asked again. The engine now asks the model about it once
  more when the next token is a sign or a number that both layouts type alike (`=`, `+`, `==`, `+=`, `2`), and a part of
  the model of its own answers from that token, the letter and the text before it. A converted letter takes the sign
  along and the layout follows it, so the rest of the formula is typed in it. A dash alone is no such sign: after a
  letter it is a minus as often as the dash of a Russian sentence (`серия М - это`), and only what follows tells them
  apart. Russian letters before a number or a sign stay as typed (`ГОСТ Р 54960`, `витамин Е 60`, `50 кв м + балкон`).
- The sealed developer-chat test grows by a fourth batch of ru.stackoverflow comments written in 2024-2026, built with
  every text of the earlier batches dropped (`tools/devchat_test_batches.json`).
- The pair is `context-v3-b5ed6848d4ce` (artifact SHA-256
  `a35af45f0978f7a99c6c492dc8755259d5a208f205bf2c5cdc81c7e881cc5bf3`) with the prefix model `prefix-v2-bf3dc28f8567`:
  the pair of 0.62.0 with the new part fitted onto it. On the recorded real typing it breaks no word; on sealed test v76,
  read once, it keeps all 180 correctly typed rows and restores 176 and 177 of the 179 rows typed in the wrong layout
  with the early switch off, against 173 and 174 for the baseline pair (17 and 17 with it, where the baseline pair spoils
  one correct row); on the developer-chat test it gains and loses nothing.

## 0.62.1 — 2026-10-26

- Update Pillow, which the Windows builds use to draw the tray and application icons, from 12.3.0 to 13.0.0: the
  security advisories published against Pillow 12.3.0 and older (memory errors and endless loops in the readers and
  writers of image formats such as JPEG, TIFF, PDF and GIF, among them GHSA-8g5g-8vmr-9782 and GHSA-332p-7hrc-92wf) are
  fixed in 13.0.0. KeySwitch draws its icons with Pillow and opens no image files with it, but the library is packed
  into the Windows installers and archives. The icons come out pixel for pixel the same. Running KeySwitch from source on
  Windows (`pip install -e ".[windows]"`) now needs Python 3.11 or newer, the oldest one Pillow 13.0.0 supports.

## 0.62.0 — 2026-10-23

- A word that follows a short first word and is no word as typed, though one typo from a common word of its language,
  no longer turns the pair into the other layout: `еще тыв` (a typo of `ты`) became `tot nsd`. The engine now tells the
  model when the text before a word is its guess about the other reading of the word before, and a part of the model of
  its own answers that question from how common each reading and the nearest word to each are.
- A short Russian token that Russian text writes often and whose Latin reading is rare stays as typed after Russian
  text: `кз` in `говорит он кз домене` became `rp`, a word the English lexicon knows. How often such tokens are written
  comes from a new table counted on ten Russian corpora of the Leipzig Corpora Collection (`context-short-frequency.json`,
  CC BY).
- A Russian word typed with the English layout on in the middle of a Russian message, the layout having slipped with no
  change of language, is converted where the model used to leave it a suggestion: `я cgtie` becomes `я спешу`,
  `вопрос htity` `вопрос решен`, `волк pfdsk` `волк завыл`. A Latin word typed as meant after Russian text and paused in
  the middle is left alone, as before.
- At the pause that ends a message, a waiting first word converts with the last word when that word's sign is split off,
  as at a space: `tot rjire/` was left `tot кошку.` and is now `еще кошку.`; likewise `If not.` and `ой правда.`.
- Training on the GPU hands the frames the GPU leaves to the CPU to the worker processes: a fit takes about a quarter
  less time, its model byte for byte the same. An action model may hold up to 150 000 features.
- The pair is `context-v3-b876e862bbfe` with the prefix model `prefix-v2-bf3dc28f8567`: the pair of 0.61.0 with three
  parts fitted onto it on corpus v75. On the recorded real typing it breaks no word and fixes four; on sealed test v75,
  read once, it keeps all 189 correctly typed rows and restores all 189 rows typed in the wrong layout with the early
  switch off against 188 for the baseline pair (11 and 11 with it); on the developer-chat test it gains and loses
  nothing. The pair of corpus v74, with the first two parts, was not installed: on test v74 it restored one row fewer
  than the baseline pair, the slipped layout above.

## 0.61.0 — 2026-10-22

- A token typed in Russian letters and digits whose keys are Latin letters and digits is decided by a part of the
  model of its own when Russian text is known to write it one way or the other: `шзм6` becomes `ipv6`, `зь2` `pm2`,
  `ч64` `x64`, `2аф` `2fa` and `ншш2` `yii2`, while `1с`, `3д`, `100мс` and `2фа` stay. The model used to read every
  digit as one class: such a token stayed a suggestion, a token of one letter and digits was never converted, and a
  Russian one could turn Latin. How often each spelling is written comes from a new table counted on the 2023
  ru.stackoverflow dump (`context-alnum-frequency.json`); a token it does not count (`м67` for `v67`), one typed after
  English text and one typed in Latin letters are decided as before.
- The first word of a message typed wholly in the wrong layout converts with the words after it in four more cases:
  a word whose last key is a letter of the other layout (`T\`` is `Её`, `dc.` is `всю`), a waiting word whose next word
  converts with a sign split off (`Ша тщеб` is `If not,`), and a word the shipped lexicon lacks though Russian prose
  uses it (`jq` is `ой`). On Tatoeba sentences typed starting in the wrong layout the pair now loses 3 first words in
  6 000 to the old baseline pair, against 8.
- The engine reads its settings without copying them on every key and parses each hotkey once: a typed word costs
  about a fifth less time.
- The context model file is written one feature to a line, so that a change of the model shows in a diff; such a model
  may take up to 16 MiB.
- The developer-chat test grows by a third batch (ru.stackoverflow comments of 2024–2026, pages 13–18 of each month).
- The pair is `context-v3-e02b44de73db` with the prefix model `prefix-v2-bf3dc28f8567`: the pair of 0.60.0 with the
  letters-and-digits part fitted onto it on corpus v73. On the recorded real typing it breaks no word and fixes two;
  on sealed test v73, read once, it keeps all 191 correctly typed rows and restores all 190 rows typed in the wrong
  layout with the early switch off against 189 for the baseline pair (20 and 20 with it); on the developer-chat test it
  gains three messages and loses none.

## 0.60.0 — 2026-10-22

- A word converted at the space is no longer taken back when the next word goes the other way, if it was a term of
  the term head's class converted into Latin letters or a Russian word of one letter the rule set after an English
  term in a Russian phrase: `sendapi и botcorp` became `sendapi b botcorp`, `force push в dev` `force push d dev`,
  `qemu чтобы` `йуьг чтобы` and `gpu но` `пзг но`. In the owner's typing since 01.10.2026 ten of the thirteen words
  taken back were of these two kinds, and every one had been right. Any other converted word is still asked about
  again: `кз`, which the model reads as `rp`, goes back to `кз` when a Russian word follows.
- A sign typed right after the last letter of a word, with the layout of the other language, is a sign unless the
  boundary model reads it as the word's letter. After a click or Backspace to the end of a Russian word in the English
  layout, `,` `.` and `;` came out as `б`, `ю` and `ж` (`приветб`, `касаетсяю`), as the whole word was judged and a
  Russian word read in Latin keys always lost to its Russian reading; `.` after `сдела` is still the `ю` of `сделаю`.
- In a browser or an Electron editor, which reports its text a moment after the keys, a word whose last letters the
  field does not show yet at its space is decided on its keys, and the correction waits for the field to show the
  word (`ашкуащч` stayed for `firefox` in Antigravity, refused as a changed field). The new setting «Ждать отстающее
  поле» (`detection.field_catch_up`) sets how long: off, 0.1, 0.3 (the default), 0.5 or 1 second. A correction is
  made only once the field shows the very word typed; a click, Backspace, another window or the next correction ends
  the wait.
- The field batteries hold the owner's typing of 15–20.10.2026 (0.56.0–0.59.0, 9 614 words), and five words a
  reverted conversion had left in Latin are labelled with the Russian word meant (`redis b nats` is `redis и nats`).
- The GPU/CPU parity check of the context trainer takes 7 minutes instead of 32 on the same corpus, with the same
  frames compared: the Python reference is computed by worker processes, the frames the GPU leaves to the CPU path are
  not featurised a second time, and the curricula are built at once.
- The pair is the pair of 0.59.0, `context-v3-1ba380ab2999` with the prefix model `prefix-v2-bf3dc28f8567`, sealed
  again for this engine on corpus v71 with every weight carried (a frozen base with no head fitted); the artifact is
  the same byte for byte. On the owner's field batteries the engine breaks no word and fixes 16; the calibration and
  the developer-chat development messages are decided as before.

## 0.59.0 — 2026-10-20

- A single letter typed in the Russian layout right after a Russian word, where it stands for a Latin variable, now
  converts at the space or sign after it: `при ч равном нулю` becomes `при x равном нулю`, `результат т - 1` becomes
  `результат n - 1`. A letter meant as written stays: `да я про то ч`, `и т. д.`, `по оси Х`, `если б`, `в 2 ч дня`. A
  model head of its own answers for this class, and KeySwitch lifts its rule that a lone letter converts only through a
  curated rule there alone; a letter left at a pause, which may open a word still being typed, stays as it did.
- A Russian abbreviation of two or more parts typed in the English layout converts: `n/r/` becomes `т.к.`, `n/t/`
  `т.е.`, `l/,/` `д.б.`. Latin tokens of short parts stay as typed: `n/a`, `I/O`, `usr/bin`, `tcp/ip`, `src/app/`. A word
  with a slash after it (`dev/` of a path, `cv/` for `см.`) is decided as before: it is as often a part of a path as a
  short Russian word ending a sentence. The head that answers for the class reads the abbreviation itself, its shape,
  the words around it and how often its parts occur as words.
- A word in quotes and parts joined by colons typed in the Russian layout convert when the model asks for it: `"Boot`,
  typed as `ЭИщще`, and `std::swap`, typed as `ыевЖЖыцфз`, were refused because their other reading holds signs, and the
  refusal overruled the model there. A quote may now open the reading and close it with one sign after it, and parts may
  join by colons when the token was typed with a small letter. A sign after a word without a quote is still refused.
- The model fits faster: the prefix model is taken as installed when its seal pins the tree (it was fitted again,
  byte-identical, on every cycle), and the comparison of two candidates featurises the calibration and development
  frames alone.
- The field batteries judge a word KeySwitch was asked about at a pause and that was then typed on by the word as
  finished: its target is its reading in the layout the word was finished in, and left as typed it is right too. They
  used to take what the logging release left at the pause, which counted an early correct conversion of the first
  letter as a broken word and a conversion away from the finished word as right.
- The developer-chat test grows by batches once one is used up (each read takes whole discussions out of it): a second
  batch of ru.stackoverflow comments of 2024-2026 that the first fetch did not take, built by the same rules with every
  text of the first build dropped. A read that would draw fewer messages than a read takes is refused before it claims
  anything.
- The context model `context-v3-1ba380ab2999` (corpus v69) is the model of 0.58.0 with the variable and the
  dotted-abbreviation heads fitted onto it; every other weight is the same, and the prefix model is unchanged. On the
  owner's field batteries it breaks no word; of the developer-chat development messages it restores 34 more with a change
  to English forgotten, 23 more with a change to Russian forgotten and 2 more started in the other layout, and loses
  none; on calibration v69 it nets one frame more in each profile. On the sealed test v69, read once, it kept all 182
  correctly typed sequences and restored all 181 typed in the wrong layout without the early switch, against 179 for the
  baseline pair, and 16 with it, as many as the baseline pair; on the sealed developer-chat test (1 125 messages of the
  second batch) it restored 8 more messages with a change to English forgotten, 2 more with a change to Russian
  forgotten and 1 more started in the other layout than 0.58.0, and lost none.

## 0.58.0 — 2026-10-19

- A term of two or three letters typed in the Russian layout alone at the start of a message, in a field KeySwitch read
  and found empty, now converts at the space also when many Russian words end with it: `шь` becomes `im`, `уче` `ext`,
  `ев` `td`, which 0.57.0 kept as typed, as the end of a word being finished. Such an ending never stands alone in a
  field read empty: an edit that leaves one leaves letters before it or reopens its word, and the whole word is decided
  (`моло` finished with `дые` stays `молодые`). A pause after letters many Russian words begin with is a pause inside a
  word, and they stay: `уче`, a pause, `ба` is `учеба`. Where the field could not be read nothing changes.
- The field batteries that hold a release to the owner's own typing start each stream in the field its log shows: the
  text before the first word, whether the field could be read, the edits since the word before, and a word judged at a
  pause going on as the next one. They used to start every stream in an empty field that was read, which 60% of the
  streams did not; the replay now agrees with the logs on 99% of the stream starts, and on the logs of 0.53.0-0.56.0 it
  reproduces 13 words those releases really typed that the old replay did not, and misses 2 it did.
- A model fit carries every head of the shipped pair it does not change byte for byte and fits the changed head alone
  (tools/carry_context_heads.py); the lone-word frames stay labelled by the model that head was fitted onto, so the
  calibration and development frames do not change. Contexts are drawn from the corpus pools by consistent hashing.
  Fitted again from zero, a head moved with the contexts its curriculum drew and the rows of the corpus: the code of
  0.57.0 fitted again on a corpus eleven training rows short lost four hyphenated words of calibration, and a change
  under test lost words in heads it never touched.
- The context model `context-v3-9033af7cb039` (corpus v67) is the model of 0.57.0 with its first-term head fitted again;
  every other weight is the same, and the prefix model `prefix-v2-bf3dc28f8567` retrained byte-identical. On the same
  engine it decides calibration v67 as the model of 0.57.0 does (no calibration frame is of the first-term class); on
  the owner's field batteries it breaks no word and changes none; of the developer-chat development messages it
  restores 15 more started in the other layout and loses none. On the sealed test v67, read once, it kept all 175
  correctly typed sequences and restored all 174 typed in the wrong layout without the early switch, against 173 for
  the baseline pair, and 12 with it, as many as the baseline pair; on the sealed developer-chat test it restored one
  message more started in the other layout and lost none. The same weights did not pass test v66, where the baseline
  pair restored every row typed in the wrong layout.

## 0.57.0 — 2026-10-17

- A term typed in the Russian layout converts the first time a message holds it: `зк` for `pr`, `ЗК,` for `PR?` at the
  end of a question, `сш` in `npm ci`, `рвьш` for `hdmi`, `мгуоы` for `vuejs` and `сымю` for `csv.` stayed, as the
  model left such a term at p 0.92-0.98, below its threshold, unless the same term had been typed right earlier in the
  text. A new head of the context model answers this class (a token of Russian letters whose Latin reading is a word
  Russian technical text uses fifty times or more, while Russian text uses its Cyrillic reading fewer than five times)
  from how often each reading occurs, how many Russian words end with the token, the script of the text before it, the
  detector's score and how the word after it was given; a token the lexicon knows as a Russian word stays with the
  model as before, however rare in the tables. The end of a Russian word typed as a token of its own to finish
  a word begun earlier stays: `ев` ends 169 words of the table and `ась` 889, `зк` and `сш` one. Alone at the start of
  a message in a field KeySwitch read and found empty, a term of up to three letters converts at once, at the space
  (`йк ` for `qr`, `зк ` for `pr`), where 0.56.0, unless the early switch had already converted it, waited for a pause
  of a second and a half; a third new head of the context model answers there. Two or three letters that end many
  Russian words (`шь`, `уче`) may be the end of a word, and there they wait for the next word and stay as typed at a
  pause, where 0.56.0 converted them (to `im`, `ext`). Where the field could not be read, the text before
  the term is unknown: a term of two letters waits for the next word or for the pause, as before, and a longer one
  converts at the space (`тзь` for `npm`, `ювшые` for `.dist`). A term converted at once stays when a Russian word
  follows it: `йк истек` becomes `qr истек`.
- A short reply typed in the English layout as a whole message converts: `ytn` (`нет`) and `dct` (`все`), sent with
  Enter or left at a pause, were kept or left waiting for a next word that never came. A second new head answers a
  token of two or three Latin letters with no letter before or after it in the field, whose keys in the Russian layout
  are Russian letters, from how much more often Russian prose uses the Cyrillic reading than English prose and Russian
  technical text the Latin one, whether either occurs at all, the boundary and the case. It answers only a token whose
  counts settle it: the Russian reading counted thirty times or more and at least five times as often as the Latin one,
  which occurs fewer than thirty times and which the lexicon does not know. A token both readings count (`vs` and `мы`,
  `ds` and `вы`, `lf` and `да`) stays with the model as before, and so do Russian letters typed alone: a head that read
  them turned Russian words typed as meant into Latin (`чук`, `дес`).
- A term converted into Latin letters amid Russian text is no longer taken back by the Russian one-letter word after it:
  the layout follows the conversion, so `и` comes out as `b` and is corrected, and the engine then asked the model about
  the term again with `и` after it and took both words back (`принимай зк и` from `принимай pr b`). A one-letter
  Russian word after a term of the term head's class asks nothing now; any other word is still asked about again (`кз`,
  converted to `rp`, goes back with `в`).
- A correction made at a sign is no longer lost when a space is pressed before the sign's key comes up: the correction
  waits for its keys to come up, and the space is now deleted and typed again with it, after the sign. Typed fast,
  `bcntr?` and a space 37 ms later stayed as typed though the model converted the word to `истек,`, while the next word
  was corrected (`bcntr? но`).
- Words that look like a password go into the technical log as stars: the word typed right after «пароль», «пароля»,
  «паролю», «паролем», «пароле», «password» or «passwd» (in either layout) and every token of eight characters or more
  with both letters and digits in it, in the word itself, its readings and replacements and the words around it. A word
  typed after such a marker stays masked in later records that name it again.
- Releases are held to the owner's own typing: the field batteries rebuilt from the technical logs are replayed with the
  tree of the last release and with the new one (`tools/field_regression_gate.py`, the `field-regression` phase of the
  release pipeline and a check before a model pair's sealed test is read), and a word the last release got right that
  the new tree gets wrong stops the release. A token meant in both scripts (`ssh-агента`, `lid-режиме`) is taken out of
  the comparison, as neither of its readings is what was meant. The batteries and the gate's records stay private; the
  gate prints counts alone.
- A model pair's sealed tests are read only once the pair nets, on the calibration frames of its corpus and in every
  profile, at least what the released pair nets there (`tools/promote_context_action_pair.py`, measured with
  `tools/compare_context_candidates.py`), and once the prefix candidate's seal holds for the tree: the quality ratchet
  refuses a lower one at install, when both sealed tests are already spent. After the first sealed test the pair is
  installed, and the developer-chat test read, only if it restored more rows typed in the wrong layout than the
  baseline pair there, as the ratchet requires.
- A second sealed test from developer chat: comments of ru.stackoverflow written in 2024-2026, after every source a
  model of KeySwitch was fitted on, split into development and test by their question and typed through the engine in
  four modes (every layout change made, one change to Russian or to English forgotten, the message started in the other
  layout). The test is read once per release candidate, after its Tatoeba test passed and its development result held
  the floors (`tools/evaluate_devchat_test.py`): the candidate must net more restored messages than the baseline pair,
  lose to the released pair in none of the three modes that need a restoration more messages than chance explains,
  restore in the three together no fewer than the released pair, and corrupt no more messages than either. The receipt
  publishes the counts (`devchat_test`), and the quality ratchet recomputes the floors from them.
- The context model `context-v3-754513f80498` (corpus v65) replaces `context-v3-20be427844f6` and adds the term,
  short-message and first-term heads; the prefix model `prefix-v2-bf3dc28f8567` retrained byte-identical. On the same
  engine it decides calibration v65 with 39 and 60 more right conversions per profile than the model of 0.56.0 (41 and
  61 more lone pairs of letters the counts settle and one short reply more, one term and two and one unknown tokens
  fewer) and development v65 with 35 and 36 more; on the owner's
  field batteries it breaks no word the model of 0.56.0 got right and corrects 11 more; of the developer-chat
  development messages it restores 105 more and 10 fewer with a change to English forgotten, and 20 more started in the
  other layout. On the sealed test v65, read once, it kept all 182 correctly typed sequences (the baseline pair
  corrupted one with the early switch), restored all 182 typed in the wrong layout without the early switch against 180
  and 181 for the baseline pair, and 9 with it, as many as the baseline pair; on the sealed developer-chat test it
  restored 15 messages more and 2 fewer with a change to English forgotten, and 3 more started in the other layout.

## 0.56.0 — 2026-10-14

- A build for 32-bit Windows 10, which cannot run the x64 one: `KeySwitch-Setup-<version>-x86.exe` and
  `KeySwitch-<version>-windows-x86.zip`. User32 and Kernel32 are now called with the `__stdcall` convention their
  functions and the keyboard hook procedure use on 32-bit x86 Windows (`ctypes.WinDLL` and `WINFUNCTYPE`); the cdecl
  bindings KeySwitch had were right only where Windows has one convention, on x64 and Arm64, where nothing changes.
  The x86 installer installs wherever x86 code runs, in 32-bit mode. Its tests, the end-to-end check of the keyboard
  hook and SendInput and the silent installation run in CI under WOW64 on the x64 image: no hosted runner has a 32-bit
  Windows.
- Each Windows build updates itself with the installer of its own architecture, chosen by the platform its Python was
  built for rather than by the machine: the x86 build stays x86 under WOW64, and the Windows on Arm build now updates
  itself, as does an x64 build running on an Arm PC, which did not before. An older build on Arm does not know of
  these installers, so this version has to be installed there by hand once.
- The technical log names the platform of the build at start (`build_platform` in `engine_initialized`): one version
  ships a build per architecture.
- The release pipeline reads the tail of a phase log from its end, looks for a marker a chunk at a time and stops a
  command whose log grows past 256 MiB. A GTK renderer that had lost its Vulkan device inside Xvfb wrote one warning
  into the X11 end-to-end phase's log for 25 minutes, 37 GB, and the run reading that log whole for its summary was
  killed for want of memory. GUI tests render with GTK's cairo renderer unless told otherwise.
- The context model `context-v3-20be427844f6` (corpus v61) replaces `context-v3-83ddd9dc063a` with the recipe of the
  corpus v60 pair, so that the seal pins the Windows modules that now call user32 and kernel32 with the stdcall
  convention; the prefix model `prefix-v2-bf3dc28f8567` retrained byte-identical. On the same engine it decides
  calibration v61 with 2 and 1 more right conversions per profile than the model of 0.55.0 and one false conversion
  fewer (15 against 16: a name joined by a hyphen), development v61 with 2 and 1 more and as many false ones, and the
  owner's field batteries and the authored batteries of abbreviations, of terms typed again and of words joined by
  hyphens as the model of 0.55.0 does; the calibration sequences restore 243 of 244 without the early switch in each
  profile (0.55.0: 242 and 243). On the sealed test v61, read once, it kept all 181 correctly typed sequences,
  restored 179 of the 180 typed in the wrong layout without the early switch against 177 and 178 for the baseline
  pair, and 11 with it, as many as the baseline pair, which corrupted one correct row.

## 0.55.0 — 2026-10-14

- Pause converts the last word past the spaces and signs typed after it. A word stayed Pause's only until the next
  key, and any further space or sign left Pause nothing but switching the layout: `цуиоы` (meant `webjs`) with a few
  such keys after it stayed, and in the owner's PC logs since 01.10 nine of the sixteen presses that found the last
  word out of reach were followed by that word erased and typed again by hand. Now spaces and signs typed the same in
  every layout (`-`, `+`, `!`) keep the
  word in reach, up to eight keys after it, and the conversion types them again as they were: `цуиоы - ` becomes
  `webjs - `. A sign another in the other layout that ended the word stays as typed (`ЗК? ` becomes `PR? `). A
  letter, Backspace, the arrow keys, a click, Enter and Tab end the reach as before, and a token of such signs alone
  is no longer what Pause converts instead of the word.
- Pause on a token of parts joined by a sign typed the same in both layouts converts its last part when the parts
  before it are settled as typed. `lid-'ne` became `дшв-эту`, and the owner pressed Pause again and typed the part
  anew; it now becomes `lid-эту`, as the automatic correction of joined parts decides (`mongo-cthdbcf` is
  `mongo-сервиса`). A head that itself reads as a word in the other layout leaves the token whole (`ghbdtn-vbh` is
  `привет-мир`), and Pause on a token a correction typed takes back all of it. The log's
  `manual_conversion_scheduled` records the characters kept in front (`kept_head_characters`) and the keys typed
  again after the word (`trailing_characters`).
- The undo shortcut (`Ctrl+Alt+Z`) no longer rewrites text typed after the corrected word. Undo deletes the corrected
  word and its boundary and types the original back, and it stayed available when another word, or a dash between
  words, followed the correction: `ghbdtn vbh ` (`привет мир `) and undo gave `привghbdtn `. Undo now requires the text
  before the caret to end as the correction left it; otherwise it reports that the correction can no longer be undone.
- The protection Pause gives the word being typed ends with that word. After Pause on an unfinished word the next
  word typed in the chosen layout was protected from automatic correction however much later it came: Pause made
  `ля` into `kz`, the arrow keys left the word, and a minute later `ntcn` at the start of another field stayed as
  typed (the owner's log, 13.10.2026). The same held for a word whose early switch was undone. Now leaving such a word
  unfinished (the arrow keys, a click, a shortcut, another window) ends its protection; a layout the user picks
  still protects the next word whatever comes before it. The log names the protection's source (`current_word`).
- A term typed in the Russian layout amid a Russian phrase is converted when the same text already holds it typed
  right: `webjs не дает информацию ... дело в цуиоы` gives `webjs`. The context model saw only the two words next to
  a token, and `цуиоы` stayed four times in one session in a chat input of VS Code, twice after `webjs` typed a few
  seconds before. A token no table counts typed in the English layout after Russian text is decided by the same new
  part of the model (`htpdt` in a Russian sentence is `резве`); a Latin name or term typed right stays. The context
  model gains a head for such tokens (`unknown|`): four letters or more of one script, not in capitals, its Cyrillic
  reading unused in Russian prose, after Russian text - Latin letters in either layout, Russian letters only after
  their Latin reading earlier in the text. Without that echo Russian letters stay with the model as before: fitted on
  them too, the head converted slang, truncations and brands written in Cyrillic (`пукты`, `иишку`, `гупшуп`) in the
  owner's typing, so a term typed in the Russian layout the first time in a text is still left to Pause, which now
  reaches it past the spaces and signs after it. On the owner's field batteries, on the same engine, the pair converts
  2 more words right than the 0.54.0 pair and none wrongly that it kept; the authored echo battery converts 20 of 20
  instead of 18.
- A Russian word typed in the English layout whose last letter sits on a sign key (`х` on `[`, `ю` on `.`) is
  converted in the middle of a sentence too. The boundary model cannot tell whether such a key ends the word as a
  sign (`vbkkbjyf[` is `миллиона` and a bracket or `миллионах`), so the token waits for the next word, and only the
  first words of a line were taken along when that word converted: `в 2 vbkkbjyf[ cdtnjds[` became
  `в 2 vbkkbjyf[ световых`, and the same left `неверностью`, `дикую` and `трудах` in sentences the pairs are measured
  on and `начинаю` in the owner's typing. Such a token was decided neither with the words before it nor at all, so
  it is now asked about wherever it stands on its line, with the text before it, and taken along on the model's own
  conversion only, not on a suggestion the detector confirms: the detector reads `it.` as no English word and `шею`
  as a Russian one. When its other reading is no word, it is asked only if the orthotactic model reads its keys as
  the other layout's language (`vehpbkrf[` is `мурзилках`; `repo,` and `UI,` stay), and a token the code guard keeps
  whole (`-PHP,` before `значит`) is no such token. A word converted at a pause with a sign after it (`rjire/`
  ending a message is `кошку.`) takes such tokens along as at a space, a word waiting for it among them. On the
  development rows of the class both pairs restore 33 of 37 instead of 17. The log names a token left unasked for
  its keys (`kept_word_not_asked`).
- A Russian word of two joined by a hyphen, typed in the English layout, is converted when each half is an English
  word as typed: `Re-re!` after a Russian sentence is `Ку-ку!`. No term table counts a hyphenated word, so the context
  model read no count of such a token at all, though its words tell the language (`ку` occurs in Russian prose, `re`
  nowhere in English prose), and it kept the token at p=0.99. The context model gains a head for these tokens
  (`joined|`) that reads how often the most and the least frequent word of each reading occurs in its language's
  prose and whether the token repeats one word, fitted on the words joined by hyphens of the training text, typed as
  written and in the other layout.
- A word the user excluded, or one a rule of theirs keeps, is no longer converted with the word after it. When the
  next word converted, the engine asked the model about such a word again, and an excluded `tot` before `ghbdtn`
  became `еще привет`.
- Seals, the release receipt and the engine reports are written indented, keys sorted, instead of on one line, so that
  they read in an editor. A file whose bytes something pins stays as it was: the installed weights (their SHA-256 is
  in the receipt and the installers, and indented they would outgrow their 8 MiB cap), the history files named by the
  hash of their own bytes, and the frozen families' seals and reports, which CI compares byte for byte. The
  development histories and reports nothing hashes are rewritten indented once.
- The context model `context-v3-83ddd9dc063a` (corpus v60) replaces `context-v3-8849f92656fd`: the frozen base of the
  pairs since 0.44.0 with three heads fitted onto it - for abbreviations after Latin-script text, for tokens no table
  counts (`unknown|`) and for words joined by hyphens (`joined|`), which chooses its epoch on its own development
  frames while the other heads are ranked without its weights - so that the seal pins the changed engine; the prefix
  model `prefix-v2-bf3dc28f8567` retrained byte-identical. On the same engine it decides calibration v60 with 10 and 6
  more right conversions per profile than the model of 0.54.0 and one more false (16 against 15: two spellings of the
  Russian name `эль-халфы` read in the English layout, while `V-Belt` is no longer read in the Russian one),
  development v60 with 121 and 115 more and as many false ones, the owner's field batteries with 2 more words right
  and none wrong that the 0.54.0 model kept, a term typed again after the same term typed right 20 times of 20
  (0.54.0: 18) and a Russian word joined by a hyphen typed in the English layout 10 times of 10 (0.54.0: 7). Of three
  such terms quoted in a bug report as they were typed by mistake (`webjs набралось как цуиоы`), meant as typed, it
  converts all three, where 0.54.0 left one, and of the authored abbreviations after Latin-script text it converts one
  more Russian one (`deploy staging ЗП` becomes `PG` without Hunspell, at p=0.991) and restores one Latin one typed in
  the Russian layout fewer (`Ask РК about the leave`). On the sealed test v60, read once, it kept all 185 correctly
  typed sequences, restored all 185 typed in the wrong layout without the early switch against 182 and 183 for the
  baseline pair, and 13 with it against 12; the baseline pair corrupted two and one correct rows. The pairs of corpora
  v55-v59 were not installed: the corpus v55 pair's seal was withdrawn before a release, test v56 restored one row
  fewer than the baseline pair, on tests v57 and v58 the pairs restored exactly the rows the baseline pair did (180 of
  182, 196 of 197), short of the margin, and the corpus v59 pair, which passed test v59 (193 against 192), sealed
  files the strict type check of CI failed. The rows both pairs lost on tests v57 and v58 were a word ending in a
  letter on a sign key in the middle of a sentence, an unknown name opening a message and `Ку-ку!` typed in the
  English layout; the first and the last are now restored.

## 0.54.0 — 2026-10-13

- A word typed in the wrong layout that the context model only suggests converting is converted when the detector
  converts it too. The model's suggestion leans to the other layout without the certainty of its threshold, and a word
  no lexicon holds was left as typed there (`byzpt` for `инязе`, `ntby` for `теин`) while the detector, and the
  baseline pair, converted it; in the owner's typing such words were meant converted in 6 of the 7 cases of more than
  one letter (the seventh, `lokim`, was meant as typed). Where the detector keeps the word, the orthotactic model may
  settle a suggestion as it does for the context-v1 models. A lone letter still converts only by a curated rule, and
  the model's keep and wait stand. On the owner's field batteries 15 more words are converted right and 20 fewer are
  missed, with no more converted wrongly; the term battery fixes 25 terms of 35 instead of 23 and the Russian
  abbreviation battery 28 of 30 instead of 26; the development and calibration sequences lose no restoration and
  corrupt nothing.
- A one-letter Russian word typed in the English layout after an English term is corrected when the term was typed in
  the middle of a line too. The rule reads the words before the term, and it read only the words KeySwitch saw typed:
  after a click into `почему я не вижу  /home` the words `в vscode d` gave it no Russian word before `vscode`, and `d`
  stayed. It now reads the field's own text before the word when the stream of keys has none.
- A word joined to another by a hyphen, or by another sign typed the same in both layouts (`_`, `+`, `=`), is decided
  on its own when the token is not right as a whole. An English term and a Russian word joined by a hyphen are common
  in Russian prose, and the layout the term was typed in often types the word after it: `mongo-cthdbcf`, `lid-ht;bvt`
  and `multidevice-htitybz[` stayed in the owner's logs (`mongo-сервиса`, `lid-режиме`, `multidevice-решениях`), since
  the token was judged whole and its whole other reading (`ьщтпщ-сервиса`) is no word either, and `docker-j,hfp`
  became `вщслук-образ`. The part after the last joining sign is now asked about as a word of its own, behind the head
  as typed, and converted alone when the model converts it and, for a token it would convert whole, keeps the head
  alone (`ИИ-ассистент` typed in the English layout still converts whole). A sign at the end is replayed with the part
  (`mongo-сервиса.`), and Pause after such a correction takes back only the part. The head is never replaced: a head
  that itself reads as a word in the other layout leaves the token whole (`ьщтпщ-сервиса` typed in the Russian layout
  stays), and so do a part of one letter (`usb-c`, `plan-b`) and a token the code guard protects (`user_name`,
  `foo=bar`, `user@host`). A sign that is a letter in the other layout remains a letter of the word (`,` is the `б` of
  `cj,thb`, `собери`). Of 24 authored hyphenated tokens, typed in either layout and corrected at a space or at a
  pause, all now end as meant; terms and words typed right as a whole (`какой-то`, `из-за`, `e-mail`,
  `state-of-the-art`, `node-telegram`) stay. The log records each such question as `joined_part_decision`.
- The context model `context-v3-8849f92656fd` (corpus v54) replaces `context-v3-d26f82e59d8b`: the recipe of pairs
  v39-v53 retrained on a new corpus, so that the seal pins the changed engine; the prefix model
  `prefix-v2-bf3dc28f8567` retrained byte-identical. On the same engine it decides calibration v54 as the model of
  0.53.0 does, and its head for abbreviations after Latin-script text keeps 28 of 30 Latin-script abbreviations and
  fixes 19 to 20 of 20 without the early switch (0.53.0: 27 and 18 to 19), with two more right conversions on
  development v54 in the reference-dictionary profile. On the sealed test v54, read once, it kept all 187 correctly
  typed sequences and restored 186 to 187 of the 187 typed in the wrong layout without the early switch against 185
  for the baseline pair, and 16 with it, as many as the baseline pair. The pair of corpus v53, on the engine without
  the confirmed suggestions, was not installed: on test v53 it restored one row fewer than the baseline pair without
  the early switch, a short Russian message whose last word was typed in the English layout. Of 345 development
  sentences of that shape, the corpus v53 model with the confirmed suggestions restores 343 and the baseline pair 342.

## 0.53.0 — 2026-10-13

- The pause correction now comes after 0.7 s of no typing instead of 1.5 s. A word typed in the wrong layout switches
  as early as the early switch is sure of its first letters; when it is not, the word is converted at the pause, and
  with the layout's wrong letters on screen the typist slows down and waits for it in the middle of the word (`умук`
  became `ever`, `сщьз` `comp`, `тщге` `nout` only after 1.5 s of waiting, the owner's logs of 0.47-0.52). A pause
  inside a word that may still become a word of its layout stays a pause to think and corrects nothing, as before.
  Replayed through the engine, the 239 hesitations of 0.7 to 1.5 s inside a word in those logs end as before but for
  two, converted right and earlier (`шзеф` for `iptables`). A settings file that carries the old default takes the new
  one once (settings schema 8); a pause chosen in the settings is kept. A word waiting for its neighbour (`tot` before
  `ghbdtn`) is still settled no sooner than 1.5 s after its space, so a thought between two words leaves the next word
  its say, and the sealed sequence protocol runs at its own 1.5 s as before. The pause is measured against its
  deadline as a caller computes it, so a delay with no exact binary value, as 0.7 s, fires at its mark (`now - last`
  read 0.6999999999999993 for 0.7 s after 10.0 s).
- A word that waited for its neighbour and was decided at a pause is now corrected at the pause. The model asks to
  wait on a word whose layout only the next word can tell (`tot` may be `еще`); when no next word comes, the pause
  asks the model once more, and a conversion it decides there used to be left pending until the next key came up. By
  then that key was in the field after the word, and the correction typed it again in the other layout: `tot` and a
  space, a pause and `вход` gave `еще dход`. Being a correction at a pause, it is now made only while KeySwitch is on
  and corrects at a pause, and a key still held at the pause puts it off to a later moment (logged once as
  `context_wait_deferred`). The owner's logs since 01.10.2026 hold no such settled wait, so the case is rare; the
  tests had checked the pending plan rather than the text on screen.
- A word converted at a pause before its space is now asked about again when the next word goes back the other way, as
  a word converted at its space has been (`vs code`). A correction at a pause leaves the word open, its space then
  commits the converted reading as a word of its own, and the engine kept no claim of the next word on it: an English
  message opening with a token whose sign is the key of a Russian letter (a capital, an apostrophe and a lowercase
  letter) was converted at the pause, the next English word, typed in the Russian layout that followed, went back to
  English, and the first word stayed Cyrillic. Of 676 such authored openings followed by an English sentence, replayed
  as the sealed sequences are, the installed model left 262 corrupted and leaves 73 now, the ones whose Cyrillic
  reading looks like a Russian word (`Сэр`); the development sequences, the owner's field batteries and the term
  battery decide as before, and the abbreviation batteries keep 58 Russian abbreviations of 60 in Russian prose
  instead of 55 and 28 of 30 after Latin text instead of 27.
- Keys at the end of a word that type a sign in the other layout are split off, the word is judged without them and,
  if it converts, they are replayed with it, at a pause as at a space, and now for keys that type another sign there
  too. `текст.` typed in the English layout is `ntrcn/`: the period is the `/` key, the word was judged with the
  slash, and the model, sure of `ntrcn`, was unsure of `ntrcn/`; it stayed as typed even at a space. `What.` typed in
  the Russian layout and left without a space (a one-word message) was judged whole at a pause, with its period, and
  the check that a word must not turn into something that is not one refused the conversion. A key that is a letter in
  the other layout counts as a letter of the word (`Ct,z/` is `Себя.`); a token with digits or signs inside is still
  judged whole. Of 160 authored one-word English messages closed by `.`, `,`, `;` or `'` and typed in the Russian
  layout, replayed as the sealed sequences are with the early switch on, the installed model restored 116 and restores
  155 now; of 1,500 Russian one-word messages closed by a period and typed in the English layout, the same model
  restores 1,460 instead of 1,426 with the slash split off, and of 800 with a letter on a sign key all 800, where
  0.52.0 restored 798; one more development sequence is restored without the early switch.
- A one-letter word typed in VS Code is no longer refused as typed into a changed field. VS Code with its
  screen-reader support off shows the accessibility interface only an input buffer of at most one character; since
  0.50.0 such a read after a longer word is not taken for the text, but a one-letter word was never covered, and
  the buffer, holding the space in flight, did not hold the letter: `b` for `и` after `vscode` and `d` for `в` stayed
  as typed until `Pause` (the owner's PC, 0.52.0). A read of at most one character that does not hold the typed
  letter is now the buffer too, and the word is decided on the keys the engine saw; a read that holds the letter is
  still the text.
- A word typed in front of text already in a field is decided as a word typed at its end. The model is no longer given
  what the field shows right of the caret, only the right-hand neighbour the engine itself knows: the word it is about
  to convert or the word it kept. The sealed sequence protocol never reads the field, and the corpus holds right-hand
  text only as a sentence's own continuation, so the model took its script for the word's language: Russian typed in
  a VS Code chat box in front of English text already there turned `мне` into `vyt`, `нет` into `ytn` and `кеш` into
  `rti` at p=0.995 to 0.9999, and `vyt` typed for `мне` stayed (the owner's laptop, 0.38.1 and 0.52.0: 7 false
  conversions and 6 missed words in 102 words typed in front of such text). The owner's PC, with 470 words read with
  text right of the caret, showed no gain from it. A letter typed into a written word is still decided as the whole
  word, with the text before it. The length of what was read there stays in the log (`withheld_after_characters` of
  `context_decision`).
- The context model `context-v3-d26f82e59d8b` (corpus v52) replaces `context-v3-6291162f5dbd`: the recipe of pairs
  v39-v46 retrained on a new corpus, so that the seal pins the changed engine; the prefix model
  `prefix-v2-bf3dc28f8567` retrained byte-identical. On the same engine it decides calibration v52, the development
  sequences, the owner's eleven field batteries and the abbreviation and term batteries as the model of 0.52.0 does,
  but its head for abbreviations after Latin-script text keeps one of 30 Latin-script abbreviations fewer without the
  early switch (27 against 28) and, on development v52, makes one right conversion fewer and two false ones more in
  each profile. On the sealed test v52, read once, it kept all 193 correctly typed sequences, where the baseline pair
  corrupted one, and restored 189 of the 192 typed in the wrong layout without the early switch against 188 for the
  baseline pair, and 15 with it, as many as the baseline pair. Five pairs before it were not released: on test v47 the
  corpus v47 pair corrupted one correctly typed row (an English message opening with a capital, an apostrophe and a
  lowercase letter, converted at a pause; the baseline pair corrupts it too); on tests v48 and v50 the corpus v48 and
  v50 pairs restored one row fewer than the baseline pair with the early switch (a one-word English message with a
  closing sign typed in the Russian layout, and a one-word Russian message closed by a period typed in the English
  layout); the corpus v49 pair passed test v49 but sealed an engine whose pause deadline depended on rounding; and the
  corpus v51 pair passed test v51 but sealed the engine that still gave the model the text right of the caret. The
  engine fixes above for words at a pause and for signs at a word's end come from them.
- The quality floor on restorations without the early switch changes from a margin of 10 rows over the frozen baseline
  pair to a margin of 1 and a share of 0.97 of the rows typed in the wrong layout
  (`tests/fixture_values/quality_floors.py`). The engine fixes above correct words for the baseline pair as well: on
  test v52 it restores 188 of 192 such rows and on test v51 179 of 185, so even a pair restoring every row would have
  a margin of 4 and 6, and the margin had come to measure how often the baseline pair fails. The pairs of corpora
  v49-v52 restored 0.983, 0.957, 0.973 and 0.984 of those rows; the installed pair must still restore more than the
  baseline pair and corrupt no correctly typed row.
- The context-v3 trainer's GPU back end runs again: frames whose lone letter has a sign right after it, which the
  message-start rule reads since 0.43.0 and the CUDA kernels do not, take the CPU path, and the kernels agree with
  the trainer's Python on 12,000 frames of corpus v47 (`tools/context_action_kernels/parity.json` refreshed).

## 0.52.0 — 2026-10-10

- The Windows (x64 and ARM64) and macOS builds move to Python 3.15.0 from 3.14.8, as do LogCourier's packages:
  Nuitka 4.3 compiles KeySwitch on 3.15 and the result passes the same smoke, installer and upgrade checks, and
  setup-python now serves the 3.15.0 final on every runner. CI tests the Windows and LogCourier code on 3.15 alone,
  without the 3.14 entries beside it; Linux keeps testing on Ubuntu 26.04's own Python 3.14, the interpreter the
  `.deb` runs on. The intent model rebuilt on Python 3.15.0 is byte-identical (artifact, manifest and test report), and
  `model/intent_v1/build-environment.json` now records that rebuild, as the Windows builds have to ship the
  interpreter series it names. Its environment probe moves in one cell only, `unicode`: Python 3.15 carries Unicode
  17.0.0 instead of 16.0.0, which changes 4,806 code points, none of them a letter of the English or Russian layout
  (the only one in the Latin, Cyrillic and punctuation blocks is U+0295, a phonetic letter no layout types).
  Nuitka 4.3 warns that it supports 3.15 only experimentally, and comtypes 1.4.17 that the `IntFlag` enumerations
  it generates from a type library may behave differently on 3.15 when they hold negative members
  (enthought/comtypes#894). KeySwitch reads no enumeration from the UI Automation wrapper, only plain integers it
  names itself, and the check after each Windows build confirms on 3.15, for x64 and ARM64, that the built
  executable opens its UI Automation bridge.

## 0.51.0 — 2026-10-10

- The first word typed after KeySwitch starts no longer holds up the keyboard. The context model read its term
  frequency table (4.5 MB) and the identifier lexicon on the first question it was asked, and the orthotactic model
  bound its dictionaries on its first score, normalising the Russian lexicon supplement once more. That parsing and
  sorting holds the interpreter, and the keyboard hook's thread waits for the interpreter before any key reaches a
  window: every slow hook answer in the owner's logs since 0.46.0 (`input_delay`, once per start, 31 to 249 ms) came
  with the first word the model was asked about after a start. The model now reads its table as it loads (a
  context-v3 model without it no longer loads, as a schema-7 model did not), and the policy reads the identifier
  lexicon and makes the orthotactic model's first score as it starts, before the hook is installed. On a cloud
  machine the first word took 757–891 ms to decide, with a thread like the hook's kept waiting up to 142–185 ms at a
  time; it now takes 26 ms, with waits of 7–8 ms, about as long as every later word.
- The context model `context-v3-6291162f5dbd` (corpus v46) replaces `context-v3-86437b6d1577`: the recipe of pairs
  v39–v45 retrained on a new corpus, so that the seal pins the changed engine. It decides the owner's nine field
  batteries (two of them new, from the logs of 09–10.10.2026), the abbreviation and term batteries, calibration v46
  and the development sequences exactly as 0.50.0 does; on development v46 its head for abbreviations after
  Latin-script text decides ten of its curriculum frames differently (eight right conversions gained, two lost). On
  the sealed test v46, read once, it kept all 193 correctly typed sequences (the base pair corrupts one with the
  early switch) and, without the early switch, restored 178 of the 192 typed in the wrong layout against 156 for the
  base pair. The prefix model `prefix-v2-bf3dc28f8567` retrained byte-identical.
- Build and test tools move to their newest releases: Nuitka 4.3 (from 4.2), mypy 2.4.0 (2.3.1), coverage 7.16.2
  (7.15.4) and comtypes 1.4.17 (1.4.16); LogCourier takes PySide6 6.12.0 (6.11.2) and PyInstaller 6.22.3 (6.22.2).
  Pillow, pystray, PyGObject-stubs, NumPy, CuPy and the CUDA toolkit were already the newest, as were the GitHub
  Actions. The macOS builds run on the macOS 26 runners (Apple silicon and Intel) and the Windows ARM64 jobs on the
  image with Visual Studio 2026, as the x64 ones already did. The macOS build now refuses a bundle with a binary that
  asks for a newer system than macOS 13, the oldest the README promises, so a newer runner cannot raise it unnoticed.
- Python 3.15.0 (released 09.10.2026): the whole suite passes on it with 100% branch coverage (PyGObject 3.58.1,
  NumPy 2.5.3), as do LogCourier's checks and tests, and CI now runs the Windows tests, the Windows installer build
  with its smoke test, and LogCourier's tests on 3.15 beside 3.14. The released builds stay on Python 3.14.8 for
  now: Nuitka 4.3 compiles 3.15 only experimentally and itself advises 3.14, setup-python serves no 3.15.0 yet
  (only its release candidate), and the intent model was built on 3.14, the interpreter series a build has to run
  (`model/intent_v1/build-environment.json`); moving to 3.15 means rebuilding and resealing that model.

## 0.50.0 — 2026-10-10

- A field read through the accessibility interface that shows only an editor's input buffer no longer refuses the
  word. VS Code with its screen-reader support off takes keys through an input it keeps empty, and that input is what
  UI Automation reads: on the owner's laptop every read after `ghbdtn` held one character around the caret
  (10.10.2026), so the word was refused as typed into a changed field (`текст активного поля изменился`), or, after a
  click, as typed into another word, the early switch was refused as well, and only `Pause` converted it. A read of
  at most one character after a longer word is not the text the keys went into: the decision, the early switch and
  the check for a word begun inside another one now take the keys the engine observed, as they do where a field
  cannot be read at all, and the context decision says `field_input_buffer`. A read with more than that and without
  the word is still a changed field: `hbdtn` after `ghbdtn` lost a letter, and erasing the word there would take one
  before it.
- The context model `context-v3-86437b6d1577` (corpus v45) replaces `context-v3-e6e581145f16`: the recipe of pairs
  v39–v43 retrained on a new corpus, so that the seal pins the changed engine. It decides the owner's six field
  batteries (through the changed engine), the abbreviation and term batteries, calibration v45 and the development
  sequences exactly as 0.49.0 does; on development v45 its head for abbreviations after Latin-script text decides ten
  of its curriculum frames differently (three right conversions gained, seven lost, one false one added). On the
  sealed test v45, read once, it kept all 196 correctly typed sequences and, without the early switch, restored 172
  of the 196 typed in the wrong layout against 160 for the base pair. A corpus v44 pair sealed the first, broader
  version of the field rule and was replaced in the branch (its test v44 was read and passed). The prefix model
  `prefix-v2-bf3dc28f8567` retrained byte-identical.

## 0.49.0 — 2026-10-10

- `Pause` pressed within 1.5 seconds of a word the engine converted at a pause, with nothing typed since, no longer
  converts the word straight back. A user who sees a word in the wrong layout stops typing to press `Pause`, and the
  pause is the very moment the engine converts the word on its own: in the owner's logs of 01–09.10.2026 every one of
  the eight `Pause` presses that came 7 ms to 1.2 s after such a correction — often held back behind its injection —
  undid a right conversion, and the user pressed `Pause` again or retyped the word. That press now counts as
  agreement (`manual_conversion_absorbed`, once); the next press converts the word back as before. Corrections made
  at a space keep the old behaviour: there a quick `Pause` undid a wrong conversion as often as a right one.
- The text before a corrected word stays the context of the next one when keys were typed while the word was being
  replaced. Those keys are held back and typed again after the word, in order, and the engine observes them like any
  typed key, yet the observed text was cleared whenever one of them was a press: after `Pause` was switched early with
  `e` typed into the switch, `нажимаю на Pause b` lost its Russian start, the rule for a single letter after an English
  term in a Russian phrase no longer applied, and `b` stayed `b` (it became `и` when the same words were typed again a
  minute later). The text is still cleared when input the hook does not hold back, such as a click, arrived during the
  replacement. In the owner's logs this applied to 19 corrections, mostly early switches.
- The context model `context-v3-e6e581145f16` (corpus v43) replaces `context-v3-309759404d7d`: the recipe of pairs
  v39–v42 retrained on a new corpus, so that the seal pins the changed engine. It decides the owner's six field
  batteries (through the changed engine), the abbreviation and term batteries, calibration v43 and the development
  sequences exactly as 0.48.0 does; on development v43 its head for abbreviations after Latin-script text decides six
  of its curriculum frames differently (one right conversion gained, four lost, one false one dropped). On the sealed
  test v43, read once, it kept all 201 correctly typed sequences (the base pair corrupts one) and, without the early
  switch, restored 186 of the 199 typed in the wrong layout against 167 for the base pair. The prefix model
  `prefix-v2-bf3dc28f8567` retrained byte-identical.

## 0.48.0 — 2026-10-09

- The Windows installer and uninstaller stop a running KeySwitch before they touch its files. Restart Manager closes
  only programs that answer the request to end the session; KeySwitch lives in the tray and its window only hides,
  so a manual installation over the running application stopped at the Preparing step with exit code 5 and left it
  running (reproduced by the new CI check before the fix), and the uninstaller could not remove the running
  executable. `PrepareToInstall` waits for the application's single-instance mutex to disappear — up to ten seconds
  for an auto-update, which the application starts and then shuts itself down, at once for a manual installation —
  then ends the process with `taskkill` and waits for the mutex again; the uninstaller does the same. CI installs
  over the application the auto-update check relaunched and uninstalls a running application, in both the test and
  the release workflow, and `tests/test_updates.py` ties the installer's mutex name to the application's.
- Windows: the keyboard layout is read from, and the switch requested of, the focused control when it runs in a
  thread of its own. Windows keeps a layout per thread; the text control of Windows 11 Notepad has its own, the one
  the user types with and switches, while the thread of the window in front keeps its old layout, so KeySwitch read
  the wrong layout there and switched one nobody typed in. Every window whose focused control shares the thread of
  the window in front is asked exactly as before, and the application name still comes from the window in front, so
  exclusions keep matching programs whose control lives in a helper process (WebView2).
- Windows: a requested layout is awaited for 1.5 seconds instead of 0.5. On 09.10.2026 VS Code Insiders confirmed one
  about a second after it was posted; the `Pause` correction had been given up as unconfirmed, the word stayed
  unconverted, and the layout that arrived was booked as the user's own pick and protected the next word. A switch
  that is still unconfirmed raises `LayoutSwitchUnconfirmed` (on macOS as well), and the engine books the layout as
  its own if it arrives.
- Windows: a modifier whose release went where the hook does not reach — a UAC prompt, the Ctrl+Alt+Del screen, an
  elevated window — is forgotten. The backend kept it held, so every later letter carried it and passed for a
  shortcut, and automatic switching stayed silent until that key was pressed again (the bug KeySwitcher and
  SimpleSwitcher users met). When a typed key comes a second after the previous one or in another window, each
  modifier still held is asked of the keyboard with `GetAsyncKeyState`; never at every key, which would race the
  user's own chord, and never for keys other programs inject or KeySwitch replays.
- Windows: the hook thread runs one step above normal priority. Windows removes a low-level hook, without a word,
  whose callback answers too late, and a thread of normal priority waits behind every busy thread of its priority.
- The context model `context-v3-309759404d7d` (corpus v42) replaces `context-v3-158f1f70aa6e`: the recipe of pairs
  v39–v41 retrained on a new corpus, so that the seal pins the changed Windows backend and engine. It decides the
  owner's six field batteries, the abbreviation and term batteries and calibration v42 exactly as 0.47.x does; on
  development v42 its head for abbreviations after Latin-script text gains seven right conversions, loses two and
  drops two false ones. Test v42 was read once and passed in both lexical profiles: all 190 correctly typed sequences
  kept, 169 of the 189 typed in the wrong layout restored without the early switch (156 for the base pair), 13 with
  it as before. The prefix model `prefix-v2-bf3dc28f8567` is unchanged (retrained byte-identical), and the prefix
  and boundary engine reports were refreshed for the new runtime.
- README: Windows 11 hides the icons of new programs, and only the user can bring `EN/RU` onto the taskbar; on a
  laptop keyboard without `Pause`, the manual conversion can be given another key on the «Горячие клавиши» page.
- The macOS build signs again when Apple's timestamp service does not answer. Signing with the hardened runtime asks
  that service for a secure timestamp; on 09.10.2026 the macos-15 arm64 build of 0.47.1 failed inside Nuitka's
  signing with `A timestamp was expected but was not found` while the same commit had built and signed on main
  minutes before. `packaging/macos-signing.sh` runs Nuitka's build and the final re-signing again, up to three
  attempts thirty seconds apart, when their output names a missing timestamp; any other failure stops the build at
  once. `tests/test_macos_signing.py` pins that, on the macOS runners' own bash as well.

## 0.47.1 — 2026-10-09

- The application is unchanged since 0.47.0: the same models, settings and decisions. The changes below shorten
  the verification every build goes through and add to the training tools.
- The context, orthotactic and boundary replays run on three runners side by side. One after another they took 6.5
  to 9.4 minutes whenever their markers were not kept, as on every release build (9.4 minutes for 0.47.0), and with
  the coverage step split they were the longest job of both workflows. Each leg runs only its replay, keeps its own
  marker under the same key as before, and the release still waits for all three.
- Test modules that build an engine for every test share its models. Building an engine loads both language models
  with the packaged supplement and parses the context model; the language models are cached, but each load
  normalises the supplement's words again (0.86 seconds a language), and the 7.5 MB context artifact was parsed again
  (0.7 seconds), so `test_engine_behaviour` spent 332 of its 333 profiled seconds building engines.
  `tests/engine_models.py` gives a module that calls `share_engine_models()` from setUpModule the model a repeated
  load returns for a language with its supplement and a fresh copy of the once-parsed installed context model; every
  other load, and a test's own patch, works as before, and the application loads its models as it did. Twenty modules
  not pinned by a model seal use it: the suite under coverage takes 1373 seconds of one core instead of 2196 (350
  seconds on four cores instead of about 560), still at 100%, and the two CI parts come to 697 and 676 seconds.
  The modules the context pair's seal pins keep loading as before; making the runtime cache the parsed context model
  and the normalised supplement itself (2196 to 1178 seconds) changes files the context seal and the intent
  model's toolchain pin, so it waits for a cycle that changes them anyway.
- The prefix and boundary engine replays parse the installed context model once per process. Each replayed row
  builds an engine, and its context policy parsed the 7.5 MB artifact again: 0.7 seconds a row, 97% of the prefix
  replay, which took 5.7 to 9 minutes of CI on 09.10 and was, after the coverage step, the longest path of the test
  workflow. The prefix replay now takes 28 seconds and the boundary replay 7 locally; both reports were refreshed
  with `--refresh-runtime` and differ only in the evaluator's own checksum in their provenance.
- CI runs the Linux suite under coverage on two runners. The step took 5.4 to 9.3 minutes of a four-core runner,
  about 37 minutes of one core, and was the longest path of the test workflow and of the release build (9.3 of
  12.2 minutes on 09.10). `tools/run_test_modules.py --part K/N` deals the modules from the largest file down in
  snake order, so the parts get a like share of the long modules (280 and 281 seconds by the CI timings of 0.47.0,
  265 and 302 locally); `tests/run_coverage.sh` runs the part `KEYSWITCH_TEST_PART` names and leaves its data
  without a report. Each part of the `verify` job uploads its data, typing and the X11, AT-SPI and tray E2E run in
  the first, and the `coverage` job joins both and requires 100% branch coverage of the union; the release
  publishes nothing before it passes.
- `tools/compare_context_candidates.py --show N` names up to N of the development and calibration frames a candidate
  decides otherwise than the first artifact, per split and profile: how its decision moved, the head class, the
  word, its other reading and the words around it. A frame keeps features, not text, so the words are spelled back
  from its character n-grams: the chains of four-character n-grams from the word's start to its end, used as often
  as their values say, kept when their n-grams of every order reproduce the frame's exactly. On corpus v41 it names
  all eight Latin-context abbreviation frames the v41 head decides otherwise than 0.46.0's (`ВЕРТ`, `ИМО` gained,
  `КОЛОР` lost, `ТС` falsely converted after English text).

## 0.47.0 — 2026-10-09

- A word read by mistake as begun inside text no longer holds the early switch back or stays as typed. The field
  is read once as a word begins, and an editor that shows a key before its caret has moved puts the word's own next
  letter after the caret: as `делай` began in the Claude app the field held `lt` with the caret after `l`, the early
  switch waited inside a word that was not there, and the word converted on the third try (09.10.2026). Of 188
  words read as begun inside text in the owner's logs, 121 had no letters around them by their decision; the early
  switch waited 55 times and 22 words were kept as typed into a changed field (`офыы` for `jass`, `здфн` for
  `play`). The first read takes the keys queued behind the first one as typed; the early switch, the boundary and
  the pause read the field again and find the word as the early switch finds it, dropping the first read when no
  letter stands before or after the word (`insertion_dropped`); a field that cannot be read or matched keeps it.
- The context model is the 0.46.0 recipe fitted on corpus v41 (`context-v3-158f1f70aa6e`; test v41 sealed before
  training and passed), so that its seal pins the changed engine. It decides every calibration frame of corpus v41,
  the owner's typing (seven batteries, the evening of 08.10.2026 among them) and the development sequences as
  0.46.0; its Latin-context abbreviation head, refitted, decides 8 of its own development frames otherwise (three
  right conversions gained, three lost, two false gained). On test v41 it keeps all 196 correctly typed rows (the
  baseline pair corrupts two with the early switch) and restores 174 of 196 mistyped rows with the early switch off
  against 159, 9 with it as the baseline pair. The prefix model retrained byte-identical.
- CI keeps the strict intent-model report for unchanged inputs. The evaluation took six to twelve minutes of a
  runner on every push (6.5 minutes on 07.10, 11.5 on 08.10, the same code and 4 workers: the runners differ) and
  was the longest path of the test workflow, while its inputs last changed with 0.33.0.
  `tools/intent_strict_inputs.py` prints one digest of every file the evaluation reads, taken from an audit trace of
  a whole strict run, and of the constant values those files use; the test workflow keeps the report under it, the
  interpreter and the dictionaries, and a kept report passes `tools/verify_intent_strict_report.py` before the
  package job takes it, as a fresh one does. The release build looks up the report kept on main under the test
  workflow's key: a release commit moves only `__version__`, which the evaluation never reads and its report
  does not carry, so the digest leaves that one line out, and the tag build evaluates only when main kept no
  report for its inputs.

## 0.46.0 — 2026-10-08

- A word finished after part of it was erased with Backspace is decided as that word: `первую игру` cut back to
  `перв` and finished as `первый` had `ый` judged a word of its own, and `sq` replaced it (0.44.0 logs,
  08.10.2026). A Backspace that erases text no word of the engine holds leaves the caret's position unknown, as a
  click does, and the next word reads the field as it begins: letters typed right after letters of their own
  layout stay as part of that word; after letters of the other layout the whole word is decided.
- A pause on the first two letters of a word no longer converts them: `иг` of `игру` became `bu` at a pause and
  `фл` of `флагом` became `ak`, and the finished words came back. Two letters that at least 100 words of their own
  language begin with and whose other reading is no word of the other language's prose are decided at the word's
  boundary; `ша` typed for `if` and `gj` typed for `по` still convert at a pause.
- `input_delay` counts only real delays: every report of 0.44.0 held a key some program sent with a time of zero,
  late by the computer's uptime. Such keys are counted apart (`unstamped_keys`) and alone log nothing; keys
  another program injects (TeamViewer's characters on the computer it controls) are timed by the hook's answer
  (`foreign_keys`), so the log of a remotely controlled computer says whether KeySwitch held its input up.
- The context model is the 0.45.0 recipe fitted on corpus v40 (`context-v3-bd091e29a2be`; test v40 sealed before
  training and passed), so that its seal pins the changed engine. It decides every calibration frame of corpus v40,
  the owner's typing and the development sequences as 0.45.0; its Latin-context abbreviation head, refitted, decides
  11 of its own development frames otherwise (five right conversions gained, five lost, one false gained). On test
  v40 it keeps all 182 correctly typed rows (the baseline pair corrupts one with the early switch) and restores 164
  of 180 mistyped rows with the early switch off against 154, 11 with it as the baseline pair. The prefix model
  retrained byte-identical.

## 0.45.0 — 2026-10-08

- A Russian abbreviation typed after Latin text stays: `/designv2 ТЗ` became `/designv2 NP` (0.44.0 logs,
  08.10.2026), and after a command, an identifier or English prose `ЛС`, `ТГ` and `НГ` became `KC`, `NU` and `YU`.
  After Latin text such a token was decided by the capitals head and the shared features, which turned it into
  the Latin reading its keys spell whatever how often each reading occurs. A head of its own now answers it
  (`latin_abbreviation_question`, prefix `labbr|`), fitted onto the frozen 0.44.0 model with how often each reading
  occurs in Russian technical text and in English prose and how often the word before it does; a Latin
  abbreviation typed in the Russian layout after English prose is restored as before (`ГЫ` is `US`). On authored
  sentences 27 of 30 such abbreviations stay against 11.
- A Latin term typed in the Russian layout after Russian text that the model was unsure of is decided beside the
  next word: `принимай зк и продолжай` became `принимай pr и продолжай`. At its boundary the model kept `зк` at
  p=0.51 against 0.49 for `pr`, and a keep never waits for the next word; asked beside it, the same model converts
  `зк` at p=1.00. A keep with a conversion at least 0.3 likely is now a suggestion
  (`CONTEXT_DOUBTFUL_KEEP_PROBABILITY`): nothing is converted, and at a space the engine waits for the next word
  as after a conversion below the threshold. Calibration and the development sequences are decided as by 0.44.0.
- A sign typed the same in either layout no longer cuts the words before it from the word after it:
  `Ytn - ult` became `Ytn - где`. The first word of a message was kept at its space, `-` waited for a neighbour of
  its own, and the converted `где` could not take `Ytn` along. Such a sign (`-`, `2`), alone after a kept word, now
  stands among the kept words: the word before it is asked with the converted word after the sign, and the sign is
  replaced along only if that word converts (`Нет - где`). A sign the other layout types differently (`.` is `ю`)
  still ends the chain. A row of sealed test v38 lost its first word this way.
- The context model is the 0.44.0 model with the Latin-context abbreviation head fitted on corpus v39
  (`context-v3-19c791a547f4`; test v39 sealed before training and passed). It decides every calibration frame
  of corpus v39 as 0.44.0. On test v39 it keeps all 197 correctly typed rows and restores 175 of 196 mistyped
  rows with the early switch off against 162 for the baseline pair, 18 with it as the baseline pair. Test v38
  was read with the corpus v38 fit of the same recipe and failed by one row with the early switch, the row the
  sign above cut apart (16 against 17 of 184; 165 against 146 without the early switch); that pair was not
  installed. The prefix model retrained byte-identical.
- The GPU trainer sends every frame of a head's class to the CPU path, the abbreviation heads included: the
  kernels do not make a head's own evidence, and a frame of the corpus v36 abbreviation head would have been
  fitted without it on a CUDA machine.

## 0.44.0 — 2026-10-08

- With the field reader on (the Windows default) a word typed with the next letter pressed before
  the space came up stays corrected: `ghbdtn vbh` stayed as typed, `z ctujlyz` too, and in VS Code
  `l` stayed for `в` (0.43.0 logs, 08.10.2026). A correction runs once the key that triggered it is
  up; by then the field shows the letters typed after the word, and the check before the correction
  refused them as a changed field and left the next word unjudged. The check now expects the text
  typed ahead (the same keys the correction deletes and types again), and a refusal names the check
  that failed (`field_check`).
- The early switch works in browsers and Electron editors: read as the fourth letter goes down,
  the field there often does not show that letter yet, and the switch was refused as a changed
  field at the fourth letter in 175 of 210 words in Firefox, 174 of 416 in the Claude app and 532 of
  2 275 in VS Code (Windows logs, 05.09-08.10.2026). A field up to two letters behind is the word
  being typed; if it is still behind when the switch would run, the switch is dropped and the word
  is corrected at its boundary as before.
- A word typed after a correction with its first letter down before the space came up is decided
  as when typed after the space: the correction types that letter again in the new layout and it
  comes back as the start of the word, but the engine kept the old layout for it, read the letter
  as a layout change in the middle of a word and cleared the text observed before it (`тфеы и`
  became `nats b`, and `b redis` stayed where `и redis` is the answer). On the owner's typing
  replayed the way a fast typist types (each next letter down before the space comes up, the
  field a key behind), 0.43.0 got 218 conversions right and missed 911 on the PC log (54 and 216
  on the notebook); this branch gets 555 right and misses 73 (138 and 20), as on the same typing
  replayed key by key (506 and 75, 115 and 19), with 42 and 19 false conversions against 40 and 20.
- The context model is the 0.43.0 recipe fitted on corpus v37 (`context-v3-2ae75d2b9e38`; test v37
  sealed before training and passed), so that its seal pins the corrected engine: it decides every
  calibration frame of corpus v37 and every word of the owner's typing replay as the 0.43.0 model.
  On test v37 it keeps all 195 correctly typed rows (the baseline pair corrupts one with the early
  switch) and restores 174 of 193 mistyped rows with the early switch off against 159. The prefix
  model retrained byte-identical.
- The diagnostics name the prefix model (`prefix_model`, the one that switches the layout while a
  word is typed) beside the intent model and the context model.
- Scrolling with the mouse wheel no longer discards the word being typed and the words before it
  (Windows, macOS, X11): a scroll moves the view, not the caret.
- On Windows the technical log says when the keyboard hook saw keys late (`input_delay`, once a
  minute at most): how many keys came 100 ms or more after their key time and how many answers of
  KeySwitch itself took 20 ms or more, with the worst of each. A typing stall the log could not
  explain so far now shows whether KeySwitch held the keys up.
- `tools/compare_context_candidates.py` scores context models on a corpus's calibration and
  development frames as the trainer does (its frames with the spans and curricula, the runtime's
  support checks, the serving threshold), per profile and head class, and counts the frames a
  candidate decides otherwise than the installed pair. The quality ratchet's calibration reference
  and the comparison before a sealed test is read were measured with session scripts until now; on
  corpus v36 the tool gives the same counts (13 967 and 13 997 of 14 403 conversions, 12 false).

## 0.43.0 — 2026-10-07

- An English message that opens with an initial, a list or a name stays as typed: `J. Smith said`
  became `О. Smith said`, `C, D and E` became `С, В and E`, `C# rocks` became `С№ rocks` and
  `D. Knuth wrote it` became `В. Лтгер wrote it` (0.38-0.42). The rule that turns a lone `f`, `b`,
  `c`, `d`, `r`, `e`, `j` or `z` opening a message into the Russian word its key spells now reads it
  as that word only when the Russian layout prints a space, nothing or a clause sign right after it:
  `J.` is `Ою` there and `C#` is `С№`, no word a message opens with, while a Russian message typed in
  the English layout is corrected as before (`f? gjyznyj` is `а, понятно`, `f& xnj` is `а? что`).
- The 0.42.0 model with its single-letter head fitted on corpus v35 (`context-v3-8a679c1eb72e`; test
  v35 sealed before training and passed) was trained and certified with the corrected rule, and is
  the base of the installed model below. It decides every word of the owner's typing replay as
  0.42.0 (726 right, 104 missed, 68 false) and every calibration frame of corpus v35; of the 51 809
  development frames one differs, a curriculum letter at the serving threshold (`typescript e csv`).
  On test v35 it keeps all 213 correctly typed rows and restores 180 of 211 mistyped rows with the
  early switch off against 159, and 16 against 15 with it on. The prefix model retrained
  byte-identical. A frozen-base fit builds only the frames that ask a head's question: its features
  are ready in 140 seconds instead of 506.
- A Russian abbreviation in capitals after Russian text stays as typed: `Страны ЕС приняли` became
  `Страны TC приняли`, `Письмо из ФНС` became `Письмо из AYC` and `Поздравляю с НГ` became
  `Поздравляю с YU` (0.37-0.42). The context model has an abbreviation head, fitted on corpus v36
  onto the corpus v35 model with every weight of that model fixed (`context-v3-55d3df05fe3a`; test
  v36 sealed before training and passed): it answers a Cyrillic token of two to five capitals that
  Russian technical text uses, whose Latin reading is letters too, with how often each reading
  occurs. The corpus no longer frames the keys of a Latin abbreviation that spell such a Russian one
  as a conversion. Of 60 Russian abbreviations written in Russian sentences for this cycle it keeps
  55 against 50, and restores the 26 of 30 Latin ones typed in the Russian layout it restored
  before. It decides every word of the owner's typing replay and every calibration frame of corpus
  v36 as the corpus v35 model. On test v36 it keeps all 214 correctly typed rows in both profiles
  and restores 186 of 213 mistyped rows with the early switch off against 171 and 172, and 17 as
  before with it on.
- The promotion preflight runs the pinned test modules a second time in a scratch worktree of the
  committed tree with the candidate pair installed, before any byte of the sealed test is read: a
  candidate that breaks one of them once installed no longer costs a test.
- The Windows installer is built beside the Windows tests instead of after them: the ARM64 job of
  the 0.42.0 release took 19.2 minutes, 10 of them the installer and its smoke test. The prefix
  engine replay runs on a runner of its own beside the other model replays: the Tests workflow took
  11 minutes instead of about 18.

## 0.42.0 — 2026-10-07

- A Russian word of one letter typed in the English layout right after a Latin term is corrected:
  `nats b redis` gives `nats и redis`, `lid f номер` gives `lid а номер`. The corpus holds no word
  of one letter, so the model had never seen one after a Latin word and kept it at p=1.00. A head
  of its own answers a letter right after a word of Latin letters, at its boundary and beside its
  next word, reading how often the words on either side occur in English prose and in Russian
  technical text: `plan b then` stays. Elsewhere a lone letter still needs a curated rule.
- The context model is the 0.41.0 model with that head fitted onto it (corpus v34; test v34 sealed
  before training and passed): every other decision is the 0.41.0 model's. On the replay of the
  owner's own typing it converts 726 words right, leaves 104 in the wrong layout and converts 68
  falsely, against 720/110/68 for 0.41.0; the development replay, the calibration split and the
  authored cases are the same. On test v34 it keeps all 201 correctly typed rows and restores 180
  of 201 rows with the early switch off against 159, and 16 against 16 with it on. The prefix model
  retrained byte-identical.
- The test suites run module by module in parallel processes (`tools/run_test_modules.py`): the
  Linux coverage step took 8.3 minutes instead of 14.7 on the CI runner and the Windows test step
  about 3 instead of 9-13, with the same 100% branch coverage. Four test modules that imported
  `tools/` only because an earlier module had put it on the path now do it themselves.
- The prefix engine replay, 21 of the 30 minutes of the model evidence job, replays its profiles,
  field contexts and variants in worker processes (1342 s to 458 s here, the same report byte for
  byte), and so does the sequence evaluation of a candidate pair (69.6 s to 25.3 s on 600 rows).
- A sealed test is read only after every check of the files its seal pins holds
  (`tools/promote_context_action_pair.py`): a committed tree, a seal valid for the corpus, strict
  typing, the named values and the pinned test modules; then the tool installs the pair, exports
  and verifies the receipt and refreshes the engine replays. A frozen-base fit reads only the frames
  that hold a weight it can move.

## 0.41.0 — 2026-10-07

- A word of two letters sent alone is corrected. The context model waited on a lone `гш` for a next
  word that never came, because every such frame of the corpus was deferred; now a lone two-letter
  word that ends at Enter, Tab, a sign or a pause is answered by a head of its own, fitted on frames
  labelled by how often each reading occurs (a reading counted at least 30 times and five times as
  often as the other, which is no dictionary word, is the one meant): `гш` → `ui`, `зщ` → `po`,
  `фш` → `ai`, `еп` → `tg`. At a space the next word still decides it, and a pair the counts do not
  settle keeps the 0.40.0 answer (`ye` sent alone is `ну`).
- The first word of a message is decided with how often each reading occurs in English and Russian
  prose. The model read those counts only for a word with text around it, so a word alone in the
  field was decided by its letters and the technical term tables: rare Russian words opening a
  message were turned into their Latin keys, and many first words typed in the wrong layout were
  left as typed. A head of its own answers a word of four letters or more with no letter around
  it, reading both counts and the detector's score delta past the bound where the shared feature
  stops. Put alone at the start of a message, the words of a development set convert falsely 16
  times instead of 26 and correct 7 415 instead of 7 041 of those typed in the wrong layout.
- The context model is the 0.40.0 model with those two heads fitted onto it (corpus v33; test v33
  sealed before training and passed): every other decision is the 0.40.0 model's. On the replay of
  the owner's own typing it converts 720 words right, leaves 110 in the wrong layout and converts
  68 falsely, against 716/119/66 for 0.40.0, and on the words the user's own correction labels
  115/35/8 against 110/40/8. On test v33 it keeps all 193 correctly typed rows and restores 173 of
  193 rows with the early switch off against 160, and 15 against 15 with it on. The prefix model
  retrained byte-identical.
- The receipt's calibration recall floor (0.977) reads the frames outside the lone-word class: the
  lone-word frames are labelled by the counts, not by text anyone typed, and pull the recall of
  every pair down (0.40.0 recalls 0.935 of all the corpus v33 frames, the new pair 0.968; outside
  the class 0.9771 and 0.9786). What the pair nets is still compared with the pair it replaces on
  every frame: 13 869 and 13 900 against 13 450 and 13 485.
- Automatic correction works again in a field that reports its caret a character or two short of
  what was typed. VS Code Insiders did so for its chat box on 06.10.2026: every word there was
  refused as typed into a changed field, a word just begun read as typed into another one, and
  only the manual conversion went through. The text before the caret, together with up to
  FIELD_CARET_LAG_MAX_CHARACTERS characters after it, has to end with the typed word for the
  correction to run; a field that holds other text is still refused, and the technical log now
  records where the typed word stood against the reported caret, as numbers only.

## 0.40.0 — 2026-10-06

- A short word that waits for its neighbour is asked again beside a next word that stayed as typed.
  A term typed in the Russian layout amid Russian prose waited for its neighbour, the neighbour was
  a Russian word right as typed, and nothing converted (`есть новые зк проверь`, `сам выполни тзь
  сш`). The engine now asks the context model once more about the waiting word (up to five letters)
  with the kept word after it; a conversion replaces that word alone, types the next word again in
  its own layout and leaves the layout there, and undo restores both words. The question has
  weights of its own, so the word decided at its own boundary is decided as before.
- The context model is the 0.39.0 model with two heads fitted onto it (corpus v30; test v30 sealed
  before training and passed): every weight of the 0.39.0 model stays, and only the question above
  and a token of two to five capitals after Latin-script text have weights of their own. `BP` in
  English prose stays instead of becoming `ИЗ`, and so do `NBA` and `VS` there; after Russian
  prose a word in capitals is decided as before, a word typed with Caps Lock (`я YT`) still
  becoming `я НЕ`. On the replay of the owner's own typing it converts 716
  words right, leaves 119 in the wrong layout and converts 66 falsely, against 707/128/64 for 0.39.0
  (the two new conversions translate terms right: `сым` → `csv`, `йуьг` → `qemu`), and on the words
  the user's own correction labels 110/40/8 against 108/42/8; development v30, the authored
  abbreviations and the engine's model tests come out as with 0.39.0. On test v30 it keeps all 201
  correctly typed rows (the frozen baseline corrupts one) and restores 175 of 201 rows with the
  early switch off against 157, and 15 against 15 with it on. It recalls 0.978 of the conversions
  of calibration v30 with 10 false ones per profile, one conversion more per profile than the
  0.39.0 model. The prefix model retrained byte-identical.
- The context-v3 trainer fits heads onto a frozen model (`frozen_base` with `heads`): the model's
  weights stay where they are because their AdaGrad accumulators start infinite, and each head learns
  on the features of its own class only, so no decision outside the class moves. It can also start
  a full fit from a model's weights (`warm_base`), and it stops when the ledger of accessed tests its
  corpus was frozen against is missing instead of framing words of tests already read.
- The context-v3 trainer runs on the CPU or on a CUDA GPU (`--backend cpu|gpu|auto`, `--jobs N`)
  and fits the same candidate, byte for byte, on either. On the CPU the curricula and the features
  of the frames are computed by the trainer's own Python in worker processes; on the GPU the
  evidence and features of the frames are computed by CUDA kernels that repeat that Python
  operation for operation, and every 64th frame is recomputed on the CPU and compared. On corpus
  v16 the model of the 0.39.0 trainer took 31 minutes; now it takes 14.5 minutes in one process,
  6 in four and 3 on the GPU. The GPU path refuses to run once the Python its kernels follow has
  changed, until a parity check on a GPU records the new sources (`tools/context_action_cuda.py
  --refresh-parity`); `auto` then trains on the CPU. NumPy is now required for training
  (`tools/install-training-accelerators.sh`, with `--cuda` for CuPy), and the trainer no longer
  writes the `features-*.jsonl.gz` files only it read.

## 0.39.0 — 2026-10-05

- A domain, an address or a file name typed in the other layout is restored. A Latin reading with
  a dot inside was refused whatever the model said (a guard of 20.09.2026 against a Russian
  abbreviation such as `дюп` becoming `l.g`), so `example.com` typed in the Russian layout stayed
  `учфьздуюсщь` with the model sure of it at p=1.0. Letters joined by single dots now pass (a
  leading dot passed already); a comma, two dots in a row or a dot at the end are still refused,
  and the installed model keeps `дюп` itself. Replayed through the engine, the owner's own typing
  has four such names corrected by hand; all four are restored now, with no new false conversion.
- The context model is retrained on corpus v26 (test v26 sealed before training and passed). On
  the replay of the owner's own typing it converts 606 words right, leaves 114 in the wrong layout
  and converts 57 falsely, against 613/113/63 for 0.38.0, and on the 239 words whose layout the
  user's own correction shows 97/34/7 against 90/41/7. On test v26 it keeps all 209 correctly typed
  rows (the frozen baseline corrupts one) and restores 188 rows against 177 with the early switch
  off and 14 against 14 with it on; on development v26 it restores 119 and 247 sequences against
  107 and 219. It recalls 0.978 of the conversions of calibration v26 with 10 false ones per
  profile; the 0.38.0 pair recalls 0.970-0.972 there with 8, and nets 93-94 fewer. The prefix model
  retrained byte-identical. What it learned:
  - A Latin abbreviation in capitals inside Russian text stays when its Cyrillic reading is a word
    Russian text hardly uses: `по версии WBC` became `ЦИС` because the lexicon knows `цис` from its
    OpenSubtitles supplement. A token of three or more capitals now has features of its own (whether
    its Cyrillic reading is known, how often Russian text uses it, the script before it), and the
    trainer frames the keys of rare Russian words typed in the Latin layout in capitals after
    Russian prose as kept, and the same keys in lower case as converted. Abbreviations the onboard
    lexicon writes in capitals (`США`, `ВДВ`) still convert, and a Cyrillic abbreviation of the
    writer's own (`ГА`) is left alone.
  - `ghbdtn@` is `привет"`: the Russian closing quote is the `@` key, and the corpus splits quotes
    off, so the model never saw a Russian word with the `@` of its quote.
  - In a phrase typed whole in the wrong layout the engine leaves behind exactly the word whose
    wrong reading is a word too (`here` is `руку`); the word after it still converts (`руку ерун`
    is `here they`).
- The corpus freezers refuse a sentence written in look-alike letters of the other script inside
  one run of letters (`pожденья`, `Алисa`) or with a lone C of the other script (`C кем`, `°C`,
  `C++`): such text was pasted, not typed, and the engine's same-key correction of it looked like
  corrupted text on a sealed test.
- The quality floor of the calibration split no longer counts false conversions against a fixed
  number: each corpus brings its own ambiguous rows (the 0.38.0 pair makes 8 false conversions on
  calibration v25 and v26 and 9 on v27, against the 7 of its own calibration). The installed pair
  must net, per profile, at least what the pair it replaced nets on the same rows. The recall
  floor rises to 0.977.
- Measured and not taken (`model/context_v3/README.md`): the corpus v22 retrain (two corrupted
  rows on test v22, as the baseline), Russian dotted abbreviations and an initials feature (`Р.Ф.`
  read as the path `H/A/`: those false conversions went, other borderline ones took their place,
  and the replay got worse), a higher keep weight, and English terms inserted into Russian
  sentences, two-letter words decided alone and lone letters left to the model, all measured
  against the corpus v19 retrain that this one replaces.
- On Windows, a program path left in the registry by another install never raises on a Python
  older than 3.14: `Path.is_file` answers False for a name too long for the file system only from
  3.14, so the check uses `os.path.isfile`.

## 0.38.1 — 2026-10-04

- Windows on Arm gets a native build: the release carries `KeySwitch-Setup-<version>-arm64.exe`
  and `KeySwitch-<version>-windows-arm64.zip` next to the x64 files. `build-windows.ps1` builds
  for the architecture of the Python that runs it, names the files after it and refuses an
  executable whose PE machine differs; the arm64 installer installs only on Windows on Arm,
  while the x64 one still installs there under emulation. Both installers share one application
  id and install folder. The release workflow builds and tests the arm64 files on the
  `windows-11-arm` runner as it does the x64 ones: the Win32 tests, the hook, SendInput and Tk
  correction E2E, a silent install, update and uninstall. The arm64 build does not update
  itself yet (its update check reports that the architecture is not supported); new versions
  come from the releases page. On that runner the Windows 11 desktop image keeps a WWAHost
  window, then the search surface, in the foreground after sign-in, which kept the E2E window
  from the front in every run of the earlier ARM64 probe; a step now closes the web-app host and
  dismisses the shell surfaces with Escape. The silent-installation smoke test of the x64 build
  gives up after fifteen minutes instead of holding a hung runner for an hour.
- The macOS release build notarizes the application and staples the ticket into the bundle
  when the repository holds an App Store Connect team API key (`MACOS_NOTARY_KEY`,
  `MACOS_NOTARY_KEY_ID`, `MACOS_NOTARY_ISSUER_ID`); Gatekeeper then opens a downloaded
  KeySwitch without the detour through Privacy & Security. A tagged build without the key
  warns that its archive is signed but not notarized. The READMEs describe the macOS
  installation, its limits, and how KeySwitch compares with Punto Switcher, Caramba Switcher
  and EveryLang, none of which ships for Linux.

## 0.38.0 — 2026-10-04

- The context model reads what context-v1 schema 7 decided by and the action scheme lacked: where
  the word stands on its line, whether a reading opens sentences of its language, and how often each
  reading occurs inside Russian technical text and in text of its own language (the packaged
  `context-term-frequency.json`). Replayed through the engine, the owner's own typing from the field
  logs of 0.26-0.36.3 (16 887 scored words on two computers, labelled by what the user did next)
  showed 0.37.0 leaving words in the wrong layout about twice as often as 0.36.3 (181 against 93),
  nearly all of them what the tables tell apart: English terms typed in the Russian layout amid
  Russian prose (`зк` is never seen inside Russian text, `pr` often), common Russian words typed in
  the English layout after an English term, Russian abbreviations converted into Latin. A token
  neither reading of which the tables can count (`1С`, `2фа`: digits in both) gets no frequency
  features; a shared "no entry" bucket made a candidate convert `работаю в 1С` into `1C`. The pair
  installed with this release (context model retrained on corpus v18, test v18 passed): on that
  replay it converts 613 words right, leaves 113 in the wrong layout and converts 63 falsely,
  against 584/181/63 for 0.37.0 and 617/93/67 for 0.36.3, and on the 239 words whose layout the
  user's own correction shows (Pause, an undo, the same keys typed again) 90/41/7 against 77/54/7
  and 86/47/8 (the replay's other labels follow what the versions that wrote the logs did, so they
  favour 0.36.3). On public text it recalls 0.977 of the conversions of corpus v18 calibration with
  7 false ones per profile (0.975 and 13-14 for the 0.37.0 model), restores 106 and 239 development
  sequences with the early switch on and off against the frozen baseline's 96 and 217 without
  corrupting correct text, and passed test v18: 190 against 183 with the early switch off, 15
  against 16 with it on while the baseline corrupted one or two correct rows and it none. `ghbdtn@`
  converts again, so three authored expectations stay disclosed instead of four; the quality floors
  take the new levels, and the two that move down say why in
  `tests/fixture_values/quality_floors.py` (the restoration margin with the early switch on,
  measured on a new test set, and the prefix replay's changed correct text).
- An early layout switch is settled when the word ends. The prefix model switches on four to twelve
  letters; the completed word used to be judged only in the layout the switch had put it in, where
  an unknown Russian word made Latin (a brand or a slang word no lexicon holds) reads as gibberish
  both ways and the model kept what was shown, so a wrong switch stayed. The word is now also asked
  about as typed, in the same field: a model that keeps it takes the switch back in one correction,
  a convert confirms it, and a model in doubt leaves the prefix model's choice standing. A switch
  that produced a word of the lexicon or of the identifier index is never taken back.
- Keys that are letters in the other layout no longer block the early switch. A word whose prefix
  held `,` `.` `;` `[` `]` or `'` (б, ю, ж, х, ъ, э in the Russian layout) waited for its boundary
  in full, because such a key may still be punctuation: in the owner's logs about a third of the
  long Russian words typed in the English layout. Only a sign key that ends the prefix waits now. On
  the frozen prefix engine replay the pair restores all 128 sequences instead of 127, 123-126 of
  them early instead of 112-114, and changes as much correct text as the replay without the prefix
  model: 20 of 160 rows, one more than with 0.37.0, a Russian word typed in the English layout after
  a `$` prompt that the replay labels a command to keep.
- A word the early switch converted counts as converted for the words before it. It reaches its
  boundary already in the other layout, so the first word of a message was never asked again: `dct`
  stayed when `ujnjdj` after it became `готово` on its fourth letter. The first words of a line are
  now asked again with it, as with a word converted at its space (`dct ujnjdj` -> `все готово`), and
  a word waiting for its neighbour is decided with it; Pause takes the phrase back to the keys as
  typed.
- Lone letters are converted by the curated rules only. The action model has no single-letter row -
  all of them sit in quarantine - and on its own it turned `ч` into `x` and `ы` into `s` at p=0.99;
  its convert now stands for a lone letter, alone or with digits (`1С`, `а1`), only together with a
  curated rule. A one-letter Russian word typed in the English layout right after an English term
  inside a Russian phrase converts by rule (`поправь env b` -> `поправь env и`): a lower-case letter
  whose other reading is a curated word converts when the words before it on its line are a Latin
  term of up to three words with a Russian word before the term and no end of a sentence in between.
  A letter that waits for its neighbour converts with it when the neighbour converts into the layout
  where the letter is a curated word (`api f gjnjv` -> `api а потом`); the model's answer about a
  lone letter before its neighbour is no opinion either. A capital letter (`plan B`) and a letter
  after English text alone stay.
- A Russian abbreviation or slang word typed as intended stays whatever the model says when Russian
  technical text uses it again and again and its Latin keys occur neither there nor in English text
  (`пдф`, `впн`; `context_policy.russian_slang`, the packaged term tables). Such a word is in no
  lexicon and reads as gibberish both ways, and the language models lean to the Latin reading: the
  candidate trained with the term evidence still turned `пдф` into `gla`. A form whose Latin keys
  are a term (`тз` and `np`) is the model's to decide.
- The action trainer can sample the questions the engine asked while public mixed text was typed
  (`model/context_v1/captured`: ru.stackoverflow, Tatoeba chat, UD Taiga; context-v1 learned from
  them since 0.35.0), TRAIN only (recipe `captured_curriculum`), and the holdout and fitting
  freezers leave out the Tatoeba sentences those questions were typed from. The installed model is
  trained without them: at half or full weight, and without the questions about the first word of a
  line, they cut Russian abbreviations converted into Latin but missed more of the words the owner
  corrected by hand and kept short words opening a message as typed (`ns`, `Lf`).

## 0.37.0 — 2026-10-03

- CI runs its Linux checks in four parallel jobs (typing, coverage and E2E; the model
  evidence replays; the detector and intent-model gates; the Debian package built from the
  gates' strict report) and keeps Nuitka's compiler cache between runs. Except on a release tag,
  it skips a model replay whose every input it has already verified on an identical tree: the
  committed sources, tools, tests and model files, the workflow file, and the interpreter,
  compiler, C library and dictionary versions (repository variable
  `KEYSWITCH_CI_REPLAY_CACHE=off` restores a replay on every run). A release tag replays every
  model in full, and the release workflow publishes only after all four jobs pass. The local
  release pipeline reuses the strict report and the byte-identical retraining replays of an
  earlier run when they are bound to the same inputs and the same machine; `--fresh-models`
  recomputes them.
- The early layout switch is on by default again, one switch away in the settings: the
  installed context-v3 + prefix-v2 pair below passed its sealed test with the switch on. A
  settings file written by schema 6 carries `early_switch: false` as the seeded default of the
  releases that kept it off; loading such a file adopts the new default once and writes schema
  7 back, so turning the switch off afterwards holds. A file without a schema version keeps its
  value.
- A word asked again with its converted neighbour is asked in terms the model was trained on.
  The schema-3 model takes `planned_next_conversion` frames only for the words it defers, up to
  three letters, and its features refuse a longer one; asking anyway returned `suggest`, which
  cancelled the wait of `руку` before `they` and, on the revisit of a converted word, took
  `привет` back when `hello` followed. A longer word now names the converted neighbour as the
  right context the field will hold (`field`), the origin it was trained on for every length.
  The lone letter a message opens with converts by the curated rule the model does not arbitrate,
  so with its neighbour converted the detector's verdict on the pair stands: `z ctujlyz` ends as
  `я сегодня` again. Four authored expectations of context-v1 that the installed schema-3 pair
  decides differently (`jr.` before `привет`, `ша` after a protected `ша `, `b/bkb`, `ghbdtn@`)
  are disclosed in `tests/disclosed_regressions.py` with the measured verdicts and stay in the
  suite as expected failures while such a pair is installed; each is text-preserving. The X11
  and native end-to-end scripts type the lone `ша` with its neighbour (`if hello`): a two-letter
  word alone waits for the next word and the two are decided together. Both scripts now judge a
  case no earlier than its settle delay and poll for a late correction until a deadline instead
  of one reading, the packaged run types its first case again when a starved runner misses the
  pause correction (each later case selects the layout the previous one ended in, so only the
  first may repeat), and the Windows E2E step runs a second time when a starved runner misses
  the engine's layout-switch confirmation once.
- Quality floors. The model protocol gates a candidate against the frozen context-v1 +
  prefix-v1 pair, not against the pair it replaces, so a retrained model could ship worse than
  the installed one and pass. `tests/test_quality_ratchet.py` holds the shipped evidence (the
  release receipt, the frozen prefix and boundary engine replays, the number of disclosed
  expectations) to the floors in `tests/fixture_values/quality_floors.py`: no corruption of
  correct text, the restoration margin over the baseline, calibration recall and false
  conversions, the serving thresholds. A floor only moves up with a better pair; lowering one
  is a stated decision of a pull request.
- A letter erased with Backspace is gone for the pause too. The Backspace re-armed the pause
  timer over the letters left, so `rjn`, Backspace, a pause converted the `rj` left behind a
  pause delay after the edit, as if the user had finished a word there. Erasing is editing: the
  pause timer is disarmed, and the next letter arms it again, as it does for a reopened word.
- Three-letter words alone are deferred only when both of their readings are plausible. The
  corpus v10 and v11 candidates turned `зум` alone into `pev` because `pev` is a Debian command
  the technical corpus teaches to restore, and left `tot привет` as typed because a waiting
  three-letter word could never be asked again with its neighbour (the planned right context
  stopped at two letters); the v12 candidate deferred every three-letter word and lost `rjn` by
  the pause and `pm2`. The trainer now defers an isolated three-letter reading only when each
  reading is a known word of the portable lexicon or a shipped identifier (`tot`/`еще`,
  `зум`/`pev`), decides one with a single plausible reading at once (`rjn`, `три`) and leaves
  one with none to the model's evidence (`зь2`/`pm2`); such words get planned lookahead frames,
  and the engine re-decides a waiting word of up to three letters with its converted neighbour
  (`PLANNED_CONTEXT_WORD_MAX_CHARACTERS`). Natural text holds almost no such pair, so a lexical
  curriculum adds every three-letter pair of the pinned lexicons and the identifier index whose
  readings are both real words or commands, standing alone with the deferred label and with
  planned-neighbour variants labelled convert, outside every sealed test's words. Encyclopedic
  Russian cites Latin names and abbreviations the monolingual base treebanks never show after
  Russian prose (an abbreviation of three capitals, a capitalised name), so a Latin citation whose Cyrillic
  reading is no word is also framed after the left context of a real Russian row of the same
  split, and once more opened by a sign typed in the Latin layout (two backticks, an apostrophe
  or a double quote), because the Russian-layout keys of those signs are letters and a
  backtick-opened citation after Russian prose read as a Cyrillic word to the corpus v19
  candidate. The pair `context-v3-7d8e1c9b2d87` + `prefix-v2-bf3dc28f8567` (corpus v16) passed
  its sealed test in both settings modes with no corruption of correctly typed text (190
  restorations against 183 without the early switch, 26 against 21 with it, 0 corruptions
  against 1–2 and 3) and the authored regressions, and is installed; `model/context_v3/README.md`
  records every candidate of the way there (v13–v20).
- The context-action trainer failed before fitting since 0.33.0: its stand-in for the lexicon
  loader refused the supplement words `build_corpus` passes. `tools/prefix_exposure_inventory.py`
  lists the words the prefix model was fitted on, which the holdout and fitting freezers require
  and nothing produced; UD Russian-SynTagRus joins the base corpus sources, half of the
  mixed-language insertion frames cite the word in a parenthesis, and the action model's
  isolated-short-word threshold is its own constant. The cloud training guide describes the full
  rebuild of the corpus from public sources; `model/context_v3/README.md` records the three
  candidates it produced (corpus v10, v11, v12): the v11 pair passed its sealed test in both
  settings modes but failed two authored regressions, which the entry above resolves.

## 0.36.3 — 2026-10-02

- Keep KeySwitch running on macOS. It read the current keyboard layout from the engine's thread
  every half second and from the event tap's thread on every key, and macOS answers those calls on
  the main thread only: on a MacBook Pro with macOS 13.7.8 the program ended within seconds of every
  start (SIGILL in `dispatch_assert_queue`). Layout calls now run on the main thread, and a thread
  that cannot wait for it keeps the layout it read last.
- Correct words typed under Caps Lock on macOS. The key translation left Caps Lock out, so such a
  word read as lower case while the field showed capitals, and the check that the field still holds
  the typed word refused the correction.
- Match hotkeys with Control or Option on letter keys on macOS, and keep them from the window. A
  letter key was named after the character it typed, and under Control that is a control code, so
  `Ctrl+Alt+Z` (undo) never matched; once it did, TextEdit also typed the key as an invisible
  U+001A, which the undo then erased in place of the word's last letter. The macOS event tap now
  keeps KeySwitch's own hotkeys from the window; on Windows and X11 nothing changes.
- Correct the first word of a sentence where the editor capitalises it, as TextEdit on macOS does.
  The check that the field still holds the typed word saw `Ghbdtn` where `ghbdtn` was typed and
  refused the correction; a first letter whose case alone changed now still marks the typed word.
- Let a pause settle a word that waits for its next word, as the context assistant describes. A
  word the model wanted the next word to decide (`yt `, `ша `) was never decided when no next word
  came: the pause that should settle it measured from a moment the engine had already cleared.
- Read Shift, Control, Option and Command on macOS. They arrive as flag changes, which the event
  tap took for releases, so no modifier ever counted as held: `Ghbdtn` was retyped as `привет`,
  `Shift+Return` was held as a plain Enter and hotkeys with a modifier never matched. Caps Lock,
  which macOS reports once per toggle, is read as a release, never as a held key. A capital is
  retyped with the Shift flag on the letter itself, since a Shift posted on its own does not reach
  the letter after it. `Shift+Return` now reaches the window at once as typed; the word before it
  is left as typed, because the line break already stands after it.
- Read the text of long fields on macOS (a note, a mail, a chat): a field over about 255 Cyrillic
  characters read as empty, and an emoji before the caret moved the caret one character right.
- Start even when the settings file holds a history limit that is not a number, instead of
  failing at every start until the file is repaired.
- Apply a full reset of the settings in the Linux window at once: the theme, the tray icon and its
  toggles kept their previous values until a restart.
- Delete the installers of earlier updates when a new one is downloaded on Windows; each stayed
  in the updates folder for good.
- Check the release tag against the packaged version before the APT repository is published, give
  write access only to the job that creates the GitHub Release, and refuse to publish an unsigned
  macOS application from a tag.
- LogCourier: a log rotated by copying (logrotate `copytruncate`) is no longer sent again from its
  start, which also sent the lines the user had chosen not to send; clearing the group no longer
  drops the uncatalogued archives Telegram keeps, and the summary counts only those it deleted.
- Training protocol: refuse the words of a sealed test by the words, not by family identifiers.
  `test-membership.json` now carries the physical aliases of every test row's form, lemmas and
  typo variants (`alias_sha256`), the evaluator records them in the access ledger, and the
  fitting extension quarantines a new family whose aliases meet the base's test or any accessed
  test. A family identifier is recomputed by every freeze from the rows it sees, so the same
  word in another sentence carried a different identifier and passed into training. A word the
  base already fits now follows its split by the same aliases, and a word fitted in two splits
  is quarantined, so no word is fitted in one split and measured in another.
- Prefix-v2 epoch selection ranks the weaker lexical profile first again. The shared selection
  rank changed on 17.09.2026 to the net benefit the context trainer fills in; the prefix
  trainer leaves it at zero, so the pooled recall decided alone, against the weaker profile.
- Context-v3 training selects an epoch only for a development threshold inside the serving
  band, instead of failing after the last epoch when the selected one lay above the ceiling,
  and the calibration plateau tolerance now holds for the pooled balance as well as the worst
  profile: a threshold whose worst profile tied the best was admitted whatever it gave up.

## 0.36.2 — 2026-10-02

- Keep the punctuation of an early-switched word when it is converted back. After the early
  switch had rewritten a word, a comma or full stop typed right after it was left out of the
  record of that word, so Pause and the undo hotkey deleted one key too few: `hello, ` became
  `hруддщ ` instead of `руддщ, `. Backspace into the word reopened it without the comma as well.
- Do not stop the engine when a timer fails. The pause correction, the deferred Enter and the
  other timers ran outside the error handling of key events: an error there - for example the
  history on a full disk - ended the worker thread while the hook kept queueing keys, and on
  Windows an Enter held for a correction was never released. A history that cannot be written no
  longer interrupts a correction already on screen; the error is shown in the status instead.
- Read a settings or rules file saved with a byte order mark, as Notepad saves UTF-8, and never
  save over one that cannot be read. Such a file was silently replaced by the defaults the next
  time any setting changed, taking the user's exclusions with it. An unreadable `config.json` or
  `learning.json` is now moved aside as `config.json.unreadable-<date-time>` before the
  defaults are used.
- Write the trimmed history aside and swap it in, as the settings already were: once the history
  is full every correction rewrites it, and a crash or a full disk during that write emptied it.
- Do not convert a lone letter after a word when context is off. The message-start exception
  (`b` alone at the start of a message is the Russian `и`) took "no context" for "no previous
  word", so with "consider context" switched off, or in an application without a name, every
  `plan b` became `plan и` and `vitamin c` became `vitamin с`. The exception now applies only
  where the engine keeps context and knows that no word came before.
- Keep reading field context on Windows after focusing a control without text. UI Automation
  answers such a control with a null pattern, which comtypes returns as a null pointer rather than
  `None`; the reader called it, failed and switched field reading off for up to a minute in every
  application. The diagnostics probe reported such a control as offering text.

## 0.36.1 — 2026-10-01

- Publish everything since 0.35.1. The 0.36.0 section below was tagged, but its Windows test of the
  rule offer failed on the build machine and nothing was published. On a slow machine both presses
  of a double Pause were already waiting when the first one's conversion ran; the second press
  counted as unknown input typed after the word, so the conversion left the text alone and the
  second press found nothing to offer. A queued press of the conversion hotkey types nothing and no
  longer stops the conversion. The half second a second press may take also starts only once the
  first conversion is on screen, so a slow program does not turn a double press into two single
  ones.

## 0.36.0 — unpublished, 2026-10-01

These changes were tagged but did not produce a published release. 0.36.1 publishes them.

- Replace self-learning with switching rules that exist only once they are confirmed. A double
  press of the manual conversion key (Pause) leaves the last word the opposite of what the
  program did - a wrong correction is undone, a missed one is made - and offers a rule above the
  caret; Enter opens the rule window, already filled in: the letters as typed, the condition
  (the word contains them, starts with them or matches them), case sensitivity and the action
  (convert the word or keep it). The rule is stored only by OK in that window. Before, a single
  Pause showed an offer that Enter accepted at once - easily by an Enter meant for the message -
  and undoing a correction silently stored a ban, so rules appeared that nobody had asked for.
  A single Pause and the undo hotkey now only fix the text. When several rules fit a word the
  most specific one decides: a whole word, then a beginning, then a part; longer letters first;
  on a tie "keep". The rules are listed, added, edited and removed on the Maintenance page (in
  Linux, in the automatic correction settings). A learning file of the old schema is converted on
  first start: a counter that had reached the threshold becomes a "convert" rule, a ban becomes a
  "keep" rule, counters that never acted are dropped, and the old file is kept as
  `learning.json.v2-backup`. The "confirmations for a rule" setting is gone.
- Do not treat keys another program injects on Windows as typing. A computer controlled through
  TeamViewer receives the remote typing as injected keys, much of it as characters
  (`VK_PACKET`) whose releases never reached KeySwitch: every Enter there waited about two
  seconds for those releases, a click during the wait dropped it, a Pause pressed on the
  controlling computer also switched the layout of the controlled one, and words made of such
  keys were judged a second time. Injected keys now reset the word, are never waited for, and
  neither hotkeys nor Enter/Tab are taken from them; the switcher of the computer where they
  are typed corrects them. The new "input from other programs" setting restores the previous
  behaviour, except for `VK_PACKET`, which is never a key that can be held or typed again in
  another layout.
- Replay a `VK_PACKET` character held behind a correction as a character (`KEYEVENTF_UNICODE`)
  instead of as a bogus scan code, and mark the replay of another program's key so it stays
  known as injected.
- Bring the rule window to the front from the hotkey: Windows lets only the program in front
  move the foreground, so the window borrows the input of the thread in front for the switch
  instead of only flashing in the taskbar. While the rule window is open, what is typed in it is
  not treated as text to correct.

- Let LogCourier clear its log group and start over. The new "clear the group and start
  again" button on the sending tab takes every pin down, deletes the group's messages a bot
  may delete and starts a new chain of catalogs, while collection and sending go on. Telegram
  lets a bot delete only messages younger than two days and refuses a whole batch for one
  older message, so the collector deletes from the newest, finds the boundary inside the first
  refused batch by halving, and names the older messages left for manual deletion. A group
  holding another collector's catalog, or one this collector never wrote to, is left
  untouched. Until now a group cleared by hand, catalog included, stopped sending for good
  with "the pin is lost or changed". Its installer release, LogCourier 0.1.4, is separate.

## 0.35.1 — 2026-09-30

- Publish everything since 0.34.0. The 0.35.0 section below was tagged, but its release job
  produced no assets: the Windows build limited the context model's term frequency table to
  4 MiB, while the program reads up to 8 MiB and the new table is 4.5 MB. The Windows build now
  uses the program's limit, and a test compares the two.

## 0.35.0 — unpublished, 2026-09-30

These changes were tagged but did not produce a published release. 0.35.1 publishes them.

- Replay a sign typed right after a corrected word in the layout the word was meant in. Typing
  Russian in the English layout, the Russian comma is Shift+/, so `ghbdtn?` is "привет," and
  `ltkf&` is "дела?"; the sign used to stay as typed ("привет?"). An address such as
  `support@mail.ru` typed in the Russian layout gets its "@" back, while a quotation mark that opened
  the word closes it and stays: `"john"` keeps both quotes. In the other direction, `hello,` typed
  in the Russian layout is `руддщб` - the comma is the key of "б": letters at the end of a token that
  are signs in the other layout are set aside while the word is judged and replayed with it if it
  converts ("hello,"), as long as at least two letters are left: "хлеб" and "чё" stay words.
- A new context model, `context-v1-789437013251` (feature schema 7). Besides the project's scenarios
  it learns from the questions the engine itself asks while public text is typed through it the way
  people switch layouts - Russian Stack Overflow messages with English terms and Tatoeba sentences,
  typed correctly, with one switch forgotten, started in the wrong layout, with typos, under a
  previous line, with letters typed back into a word, and English sentences typed wholly in the
  Russian layout - each labelled from what was meant, and from correctly typed Russian text of UD
  Russian-Taiga, so that names and slang stay. Schema 7 adds where the word stands on its line, its
  case, a dot or underscore inside the Latin reading, whether the token has letters at all, and how
  often each reading occurs - inside Russian text and in text of its own language
  (`context-term-frequency.json`): `uh` never occurs inside Russian technical text yet is an English
  word, and `гр` is in the lexicon as `на` is, but only `на` is common Russian, so an English line
  typed in the Russian layout no longer keeps its first word ("гр why"). Letters typed into a word
  and a word alone in its field are not told by the tables of their own language. The questions, how
  to re-create them and whose texts they come from are in `model/context_v1/captured/` (fragments of
  ru.stackoverflow.com posts under CC BY-SA, Tatoeba sentences under CC BY 2.0 FR and UD
  Russian-Taiga sentences under CC BY-SA 4.0, distributed under CC BY-SA 4.0); training runs on a
  small C kernel with the arithmetic of the Python loop.
- On Russian Stack Overflow comments typed through the engine (development part: 1,973 mixed and
  495 Russian ones), correctly typed mixed messages changed by mistake 49 -> 12; a forgotten switch
  back to Russian is corrected in 95.3% of messages instead of 84.0%, a forgotten switch to English
  in 81.2% instead of 52.3%, a message started in the wrong layout in 91.4% instead of 80.8%
  (Russian messages: 94.9% instead of 84.8%, still none of the correct ones changed). With a typo in
  12% of the words: 64 -> 27 changed, 83.4% -> 93.9%, 50.4% -> 79.5%, 79.7% -> 90.3%. Correctly typed
  Russian text is spoiled 1, 1 and 0 times instead of 4, 2 and 0 in 4,990 Taiga sentences, 1,976
  Stack Overflow messages and 2,000 Tatoeba sentences. On 5,000 subtitle sentences of ten disclosed
  sets typed into five kinds of field: restored 24,805 -> 24,842 of 25,000, spoiled correct ones
  55 -> 35; letters typed back into a word 24,920 -> 24,951, none spoiled; the same in Firefox. An
  independent check on fresh data passed on all 20 rows: on 5,000 new subtitle sentences restored
  24,853 -> 24,858 of 25,000 with spoiled correct ones 31 -> 19 (letters inside a word 24,956 ->
  24,965); on 9,884 Stack Overflow messages mixed text changed by mistake 175 -> 42 times, a forgotten
  switch to English corrected in 6,121 instead of 3,844 of 7,418 messages, correctly typed Russian
  messages unchanged (0 -> 0; with typos 16 -> 7); on 9,999 Tatoeba sentences English ones typed in the
  Russian layout restored 7,829 -> 7,947 of 8,000, correct ones never changed.
- Known costs: two-letter Russian words whose Latin reading is an English word, typed in the English
  layout after Russian text, are missed 38 times instead of 32 of 52 in a probe (fewer alone in an
  empty field, 40 instead of 45, and before Russian text, 19 instead of 32), and rare ones typed as
  intended at the start of a field before Russian text ("шт", "уч", "фе") are changed 7 times instead
  of once; `jr.` at the start of a message now becomes "ок." at once.

## 0.34.0 — 2026-09-29

- Correct the first words of a line together with the next word. `руку ерун` typed in the Russian
  layout used to end as "руку they": "руку" is a Russian word, and nothing before it said otherwise.
  A word left as typed at a space is now remembered; when the next word, typed in the same layout,
  is corrected, the context model is asked about the word before it once more, with the corrected
  word after it, and one correction takes both along - "here they" - and one more word back the
  same way: `рун руку ерун` -> "hey here they". A token that ends in a letter on
  a punctuation key is asked about whole: ``dc` njn`` -> "всё тот", ``t` vfnm`` -> "её мать". A sign
  split off the corrected word stays a sign: `tot ghbdtn,` -> "еще привет,".
- Only the first words of a line are taken along - no letter stands before them on their line. A
  word in the middle of a phrase was already decided with the words before it, and a Russian word
  typed as intended before a term typed in the other layout reads to the model just like "руку":
  "склонируй репо пшерги" would have become "склонируй htgj github". Only a word whose other
  reading is a word is asked again: a term typed as intended before a Russian word typed in the
  English layout (`htop gjrfpsdftn`) stays "htop", though with "показывает" after it the model
  would convert it too. Tokens without a letter ("." or "1.2") are never taken along. The context
  model is the one from 0.33.3.
- On 5,000 subtitle sentences of ten disclosed sets typed through the engine into five kinds of
  field, correctly and in the other layout, restored sentences went from 24,258 to 24,805 of 25,000,
  with the same 55 spoiled correct ones; letters put back inside a word are unchanged (24,920
  restored, none spoiled). On 500 new sentences no model had seen: restored 2,419 -> 2,473 of
  2,500, spoiled 4 -> 4; letters inside a word 2,490 -> 2,490, none spoiled; the same in Firefox.

## 0.33.3 — 2026-09-28

- Convert a short word typed in the other layout on its own. "ns" typed into an empty field now
  becomes "ты" at the space, as does "ns" after Russian text, while "ты" typed as intended stays
  even with text after the caret. If the next word turns out to be English after all - "vs code"
  typed in one go comes out as "мы сщву" once the layout follows - both words go back to
  "vs code" in one correction. The context model decides: once the next word is known, the
  engine asks it about the first word again; a word that reads clearly stays converted -
  "спасибо team", "hello привет".
- The context model (`context-v1-df0afc3ffa7f`, feature schema 6, 9 epochs) is told three more things: that
  a word is being edited in place, with the rest of it already in the other layout; that the text
  after a word is the next word the engine plans to convert rather than text already in the field;
  and that a slash stands right before the word. On 4,000 subtitle sentences typed through the
  engine into five kinds of field, correctly and in the other layout, spoiled correct sentences
  went from 46 to 42 and restored ones from 18,939 to 19,427 of 20,000; letters put back inside a
  word restored 19,948 sentences instead of 19,907, still spoiling none. Package names typed as
  intended after a Russian word and a slash are replaced by mistake less often: 66 instead of 128
  of 23,664 in a probe. On 500 new sentences no model had seen: spoiled 5 -> 3, restored
  2,342 -> 2,413 of 2,500, letters inside a word 2,480 -> 2,482, the same in Firefox.
- Known costs, measured on the same probes: six two-letter Latin abbreviations typed before
  "привет" in the English layout ("cd", "km", "lt", "rd", "td", "re") are no longer turned into
  Russian ("св привет", "ку привет"), and package names typed alone into an empty field are
  replaced by mistake 16 times instead of 12 of 1,972 ("nedb", "rfdc", "ltgt", "rehype"): they
  share letters with the lone "ns" and "ne" that now convert.

## 0.33.2 — 2026-09-28

- Read only the text of the focused field on Windows. In Chromium-based windows - VS Code and
  other Electron applications, Chrome, Edge - the reader took up to 512 characters of the page or
  window around an input, so a word typed into an empty chat box was judged by the conversation
  above it and the controls below: a Russian "ты" typed there became "ns". Every field read in
  VS Code on a real machine since 0.30 held 450 or more characters before the caret, and Firefox
  reads showed the same pattern. The reader now stops at the edges of the field: an empty input
  in Edge reads as empty instead of 512 characters of the paragraph above it, and a filled one
  reads as its own text.

## 0.33.1 — 2026-09-27

- Publish everything since 0.32.0. The 0.33.0 section below was tagged, but its release job
  produced no assets: the Windows build accepted only the context model's feature schemas 2 and 3
  and rejected the new model, which uses schema 5. The Windows build now accepts every feature
  schema the program loads, for the context model and the early layout switch alike, and a test
  compares its lists with the program's.

## 0.33.0 — unpublished, 2026-09-27

These changes were tagged but did not produce a published release. 0.33.1 publishes them.

- Decide completed words the same way in every application. The context model knew five
  applications by name, and in any other one - Firefox, Edge, a terminal - its answer was
  thrown away for the detector's. It is now trained without application names; the field's role
  (text, code, terminal) still counts, since the field itself reports it. On 3,500 subtitle
  sentences typed through the engine into five kinds of field, correctly and in the other layout,
  spoiled correct sentences went from 82 to 41 (from 45 in Firefox) and restored ones from 16,367
  to 16,579 (from 15,442 in Firefox); letters put back inside a word restored 17,422 sentences
  instead of 17,391. On 500 new sentences nobody had seen before: spoiled 13 -> 5 (8 -> 5 in
  Firefox), restored 2,318 -> 2,360 (2,193 -> 2,360 in Firefox) of 2,500.
- Convert a word typed in the other layout even when it carries a typo or a stray key: the context
  model now sees whether a reading is one typo away from a dictionary word (a letter extra, missing
  or wrong, or two neighbours swapped). "aghbdtn" - a stuck "a" before "ghbdtn" - becomes "фпривет"
  again, while technical names the detector converts by mistake, such as "nextjs" and ".zshrc", stay.
  On frequent words with one typo typed alone in the other layout: Russian words with a stray key in
  front 96.7% -> 97.5%, English words with two letters swapped 85.4% -> 92.3%, with a stray key
  89.2% -> 95.8%; Russian words with a letter dropped 85.1% -> 83.6%.
- Tell a digit by the layout of the letters around it: "pm2" and a path like "/c,jhrb2" stay,
  "зь2" typed in the Russian layout becomes "pm2". A digit reads the same in both layouts, so the
  model could not see which one it was typed in.
- A lone Latin letter right after English text waits for the next word instead of turning into a
  Russian one ("six f b i agents").
- A new orthotactic model licenses conversions the detector leaves undecided. Russian word forms from
  web text (a list derived from the fastText Common Crawl vectors, CC BY-SA 3.0) and from
  public-domain prose on Wikisource now tell Russian slang and rare words from English typed in the
  wrong layout, so "фнафер", "куафер" or the layout name "ЙЦУКЕН" typed as intended stay; stretched
  words ("каеффф", "муууу") and a stray extra key are recognised. On text its development never
  saw - English Wikipedia sentences and Russian prose by Averchenko and Leskov - it replaced none of
  6,695 correctly typed words and restored 91.9% of the wrong-layout ones; the previous model,
  measured afterwards on an earlier set of the same kind, replaced 21 of 6,755. The model file grows
  from 4.8 to 15 MB and takes about 1.2 s instead of 0.4 s to load.
- Correct words ending in -х and -ю typed in the other layout again: "каких других", "свою
  историю", "новую". The Russian dictionary supplement held 2,872 word stumps ("каки", "сво",
  "истори"), so the word without its last letter looked like a word too and the model split it
  off as punctuation. Five short names or words stop being converted from the other layout: бан,
  эми, бен, лео, тим.
- Keep a mistyped word whole when its last letter sits on a punctuation key. The word boundary
  model now sees when a reading is a dictionary word with one letter missing, so "аэроклуб" with a
  typo ending in "б" is no longer cut into a word and a comma.
- Train the early layout switch, the word boundary model and the context model on the
  dictionaries exactly as the engine loads them; they used to see a different set of known words
  than the program they served.
- Russian abbreviations outside the dictionary ("ок", "сп", "тв", "ии") stay after code or a log
  instead of turning into Latin letters; a short word typed in the other layout after code is
  converted.
- Every model is now trained anew from code that names all its values; the layout intent model is
  generation v28 (`intent-v1-8bccdf50b028`, artifact SHA-256
  `d0b90ad59a48eb7c2aa8c89680a2bc0dd2290c1e9c717068af49087c165878bb`), whose inputs also record
  the values of the named constants.

## 0.32.0 — 2026-09-24

- Read the field as a word begins after a click, a caret move or another window, and
  judge letters typed into the middle of a written word as that whole word. Clicking
  into text and typing is how a word is fixed in place - `сд|лать` gets its missing
  `е` - but the engine had seen none of that text, so the typed letters were judged as
  a word of their own at the start of an empty field: a correct `е` put back into
  `мня` became `t` at the pause, and a mistyped `t` stayed whenever the letter alone
  looked like something. Now the letters right before and after the caret are read
  when typing starts. When they are in the other layout, the fragment is decided as
  if the whole word had been typed in its layout (`cltkfnm` against `сделать`), with
  the text around the word as context, and only the fragment is replaced; a key that
  is punctuation in one layout and a letter in the other counts as a letter there (`,`
  between `те` and `е` is `б`). When they are in the fragment's own layout, it agrees
  with its word and is left alone, and the early layout switch does not fire inside a
  word. Letters put back into 1,500 sentences typed into different applications:
  corrupted fixes went from 2,619 to none, restored wrong-layout fixes from 4,390 to
  7,464 of 7,500 (in Firefox from 1,930 corrupted and 3,397 restored to none and
  7,464); ordinary typing is unchanged.

## 0.31.2 — 2026-09-24

- Decide a word in doubt together with its converted neighbour in every application.
  "tot" at the start of a message waits for the next word, and when "ghbdtn" becomes
  "привет" the context model is asked about "tot" once more with "привет" after it. It
  answered "convert" with 0.9993 in Firefox as well, but the model knows only a few
  applications by name, and outside them its answer was discarded as unsupported, so
  "tot привет" stayed in Firefox, Edge, WhatsApp, Discord, Slack and the like. That
  question comes with the neighbour the engine has just decided, so the model's verdict
  now stands there. The other question - the next word asked again after the waiting
  word's other reading - keeps the old rule outside the model's vocabulary: letting the
  model decide there too spoiled one correct sentence in the development sets. On 1,500
  sentences typed in Firefox the change restores 293 more of them without spoiling any.
  A pair is also decided together when the next word is corrected at a pause before the
  space: "привет" used to convert alone, switch the layout and leave "tot" behind.
- Show the quote typed in the Russian layout as "@" at once in Telegram. Telegram opens
  its member list only after a real "@", and that list is how mentions are made, so
  waiting for a word after the quote left it a quote. The layout does not change. Typing
  on after it writes the quote back, and the word then decides as before ("ощрт" makes
  "@john", a Russian word keeps the quotation); Pause right after the "@" gives the quote
  back as well. A quote typed right against text, such as `привет,"`, closes a quotation
  and is never shown as "@". The setting "Telegram: кавычка в начале слова — это @"
  turns the convention off.
- Offer the same range for each setting in both settings windows, and hold a value
  edited into the settings file by hand to it: the confidence threshold is 0.5–10 in
  steps of 0.1 (the Linux window offered 0.5–8 in steps of 0.5), rule confirmations go
  up to 10 (the Linux window stopped at 5), the pause delay is 0.3–5 seconds in the
  engine too (it accepted 0.2–10), and the application picker waits 3 seconds in both
  windows (the Linux one waited 2.5). Numbers inside interface texts and messages now
  come from the values they describe, so a changed value can no longer leave an old
  number in a sentence, and a check run by the test suite fails on a number written
  into a text.
- Keep every named value in one place, declared once. In 0.31.1 the constants sat at
  the top of the modules that used them, so the same meaning could still be declared in
  two modules under two names, and one of them could change without the other. All
  values of the application and its tools now live in `src/keyswitch/constants/`, one
  module per purpose (`timing`, `settings_defaults`, `keyboard`, `file_formats`,
  `training`, `release` and so on), and data that only the tests use lives in
  `tests/fixture_values/`; LogCourier has the same pair of folders. Every other file
  imports from there. The check run by the test suite now also fails when a name is
  declared in two of these modules, or when a module outside them gives a second name
  to a value that already has one. Duplicates merged on the way include the setting
  ranges of the Windows window, which now come from the same constants as those of the
  Linux window and the engine, and the modifier masks of the X11 backend. The words of
  the model sealing protocol moved from `tools/model_protocol.py` to
  `src/keyswitch/constants/model_protocol.py`. Behaviour does not change.

## 0.31.1 — 2026-09-24

- Let a word in doubt wait for its neighbour as long as the text around it stays
  context. The wait lapsed after ten seconds, so "tot", a pause to think and "ghbdtn"
  twelve seconds later gave "tot привет": "привет" was converted, but "tot" was no
  longer waiting to be decided with it. A wait now lasts the 45 seconds the engine
  keeps the neighbouring text as context, and still ends at once on another window, a
  caret move, Backspace or a changed field. Nothing else changes; the models are the
  same as in 0.31.0.
- Give every number in the code, the tests and the tools a name. A number written in
  place hides what it means and lets two places that must agree drift apart without
  anything failing: the ten-second wait above lived next to a forty-five-second context
  as two unrelated literals. Every number other than 0 and 1 is now a named constant,
  declared once in the module it belongs to and imported by the others; the defaults of
  the settings, for instance, are named in `config.py` and used both by the settings
  and by every fallback. `tools/check_named_values.py`, run by the test suite, fails on
  a new unnamed number. The files whose bytes are pinned by the seals of the shipped
  models follow when those models are trained and sealed again; until then they are
  listed in the checker. Behaviour does not change.

## 0.31.0 — 2026-09-23

- Decide a word in doubt together with the word after it. "еще" typed in the English
  layout at the start of a message is "tot", an English word too, so the context model
  asks to wait for the next word; the engine only waited for words of one or two
  letters, and "tot" stayed even when "тест" after it was converted. A word the model
  asks to wait for now waits whatever its length. A word it only suggests converting
  waits for its neighbour as well, and is asked again when the neighbour arrives but
  never at a pause, which brings no new context. When the next word is not converted,
  it is asked once more after the waiting word's other reading: "d" after "tot" is a
  lone letter, after "еще" it is "в". The pair converts only if the model converts both
  words, so "tot d " becomes "еще в " and "tot is " stays.
- Retrain the completed-word context model on scenarios where such a word is followed
  by a converted Russian word, each paired with the same word followed by nothing, so
  that only the next word teaches the decision. The new model is
  `context-v1-a5859ddfb70e`, artifact SHA-256
  `bf894c17fd33d8d0c1dc9baee5b5e9ba32e010f4512883e1a8c0f9fa9b98d4b7`: 0 false
  conversions on the 51,575 holdout rows and 22,999 desired conversions against 19,714
  by the detector alone. On 500 new sentences from film subtitles (300 Russian, 200
  English), each typed through the program in five kinds of fields, this release
  restored 2,304 sentences typed in the wrong layout where 0.30.0 restored 2,216, and
  spoiled 24 correctly typed sentences out of 2,500 where 0.30.0 spoiled 26; no
  sentence 0.30.0 got right came out wrong. Most of the gain is sentences that open
  with a short word typed in the wrong layout ("ш" for "i", "еру" for "the", "ye" for
  "ну"). After code or mostly English text "tot" still stays "tot": there the model
  takes it for the English word.

## 0.30.0 — 2026-09-23

- Keep Russian words typed after English text or code. The completed-word context
  model sees the script that dominates the text in front of the caret, and it had
  learned that a Russian word after mostly English text is a layout error: in a chat
  under an editor or in a code comment "еще" became "tot" and "ты" became "ns", even
  right after "все" or "почему". The scenarios now add conversational Russian words,
  including the everyday spelling "еще", the short English words they lacked
  entirely, and fields holding code, logs and English prose in which correctly typed
  Russian and English words stay and either one typed in the other layout is
  converted, in equal measure, so the script of the field no longer decides on its
  own. The training takes the language of the previous word from the last word in
  front of the caret, as the engine does, rather than from the whole field.
  The new model is `context-v1-79354d57e0b7`, artifact SHA-256
  `e95ae15b408192a8b93297790c665fc32bfcbec9b17a0ad37065a2d538c824c6`: 0 false
  conversions on the 50,495 holdout rows and 22,477 desired conversions against
  19,714 by the detector alone. On 500 sentences from film subtitles that no model
  had seen (300 Russian, 200 English), each typed through the engine in five kinds
  of fields, it spoiled 8 correctly typed sentences out of 2,500 where the previous
  model spoiled 23 (11 of those were "еще" turned into "tot"), and restored 2,181
  sentences typed in the wrong layout against 2,172. One case got worse: "мы" typed
  in the English layout as the first word right after English text or code now
  stays "vs" (24 of the 1,500 Russian sentences); Pause converts it.

## 0.29.0 — 2026-09-23

- Let letters added to a finished word belong to it. Deleting the space after a word
  and typing on used to start a new word from the added letters alone, so "создаш",
  a Backspace and "ь" were judged as the lone "ь", which no dictionary knows and which
  the models happily turned into "m". One Backspace over the boundary now reopens the
  word it ended: the added letters are judged with it, a further Backspace keeps
  erasing it, and Pause converts it as the current word. Deleting the space alone does
  not get the word judged a second time; only a new letter does. Nothing is reopened
  after a caret move, a second boundary, literal punctuation before the space, or Enter.

- Leave a word alone when a correction is abandoned under it. A correction waits for
  its boundary key to come up, and by then the next word has often begun; when the
  field then turned out to have changed, the letters already typed were discarded and
  the rest of that word was judged on its own, so "все" could end up as "вct". The rest
  of such a word is now left untouched until its own boundary.

- Clear learned rules without losing the rejections. Clearing local learning used to
  remove the rejections recorded when a false correction was undone along with the
  rules, so every cleared list brought the rejected corrections back. Rules and
  rejections are now cleared separately in the settings of every platform, and the
  Windows and macOS window can also delete a single entry from its list.

## 0.28.0 — 2026-09-22

- Keep Ubuntu up to date through APT. A new Linux version used to mean opening the
  release page, downloading the `.deb` and installing it by hand; the notification the
  application showed was as far as it went. The package now installs its own APT source
  and the public key that signs it, so Software Updater and `sudo apt upgrade` offer
  KeySwitch alongside every other package. Each release publishes the signed repository
  at <https://olegius88.github.io/keyswitch/>, and APT trusts that key for this
  repository alone rather than system-wide. The source is an ordinary conffile: adding
  `Enabled: no` to it or deleting it stops the updates, the decision survives later
  upgrades, and purging the package removes the file. Installing straight from the
  repository, without downloading a package first, is described in the README.

## 0.27.0 — 2026-09-21

- Learn a rule only from Enter. A manual conversion used to write the word into the rules
  the moment it ran, and the prompt that followed merely offered to finish the job, so
  carrying on typing, clicking elsewhere or letting the prompt expire left a confirmation
  nobody had given; two such conversions of the same word made the rule active on their
  own. Over thirteen days of collected logs that produced seventeen recorded rules against
  a single Enter. A conversion now only asks. Enter records the rule at once, and every
  other outcome leaves the rules exactly as they were, which is what Escape always did.
  Rules left half-confirmed by earlier versions stay inactive until they are confirmed or
  the learning store is cleared.

- Let the word decide what a quote in Telegram was. A quote typed in the Russian layout
  used to become the `@` of a mention the moment the key came up, which turned every
  quotation into a mention and switched the layout to English in the middle of a Russian
  sentence; pressing Pause afterwards repeated the same replacement instead of undoing it.
  The quote is now judged with the word that follows it, and the word alone is analysed:
  `ощрт` means nothing in Russian while `john` is a name, so `"john` becomes `@john`, while
  `"привет` stays a quotation. A quote typed against the end of a word closes a quotation,
  so `"john"` keeps both quotes and only corrects the name. A quote after a caret move or
  after the layout was chosen by hand is left alone, because those already stop the engine
  from touching the word.

- Keep the Windows accessibility reader alive. A focused element that offers no text —
  the ordinary state of a Chromium or Qt window until its accessibility tree is up —
  arrived as a null pattern and was treated as a broken provider: one such field marked
  the bridge unavailable, spent all three recovery attempts and switched reads off for the
  rest of the session. In collected logs that left 46 successful reads out of 1628, none
  of them in the editor or the chat client. Such a field is now an unreadable field, not a
  failure; retries slow down to one a minute instead of stopping for good; a bridge that
  cannot be closed is released rather than reused; and the request timeouts, previously
  tighter than a cold Chromium window can answer, are 200 ms. The log now names the
  exception class, the provider's HRESULT where there is one, and how long the last read
  took, still without formatting the exception itself, and `--diagnose` reports whether the
  focused field offers text at all.

- Keep LogCourier delivering after a long pause. The pinned catalog is now recognised by
  the SHA-256 in its caption instead of the `file_id` that Telegram reissues for the same
  document over time: a collector idle for days read a new identifier for the catalog it
  had pinned itself, reported the pin as lost or replaced, and stopped sending anything
  with no way back. A store written by an earlier version adopts the catalog pinned in the
  group, while a group with nothing pinned is still refused, so a chain of catalogs never
  restarts silently. Its installer release is separate.

## 0.26.1 — 2026-09-20

- Never replace a word with something that is not one. Six Russian letters sit on
  punctuation keys, so the Latin reading of an abbreviation such as `збс` is `p,c`; the
  detector's own conversions were already refused on that ground, but a conversion the
  context model asked for was not, and the shipped model asked for exactly that one in
  every application it knows. The refusal now covers every layer and is logged as a
  safety decision next to the model's unchanged opinion.
- Read the text in front of the caret on Windows. The accessibility reader had never
  opened on any machine but the one that built the release: comtypes writes the
  modification time of `UIAutomationCore.dll` into the interface module it generates
  and refuses that module wherever the file differs, unless the program declares itself
  frozen, which a Nuitka build does not. KeySwitch now declares it for the length of
  that one call, so the context model sees what is already in the field instead of only
  the keys typed since the last click.

## 0.26.0 — 2026-09-19

- Correct the layout on macOS. A Quartz event tap watches the keyboard, the text in
  front of the caret is read from the accessibility tree, the layout is chosen among the
  text input sources, and the word is typed again - the same engine and the same two
  models as on the other systems, which never knew which one they were running on.
  Typing `ghbdtn ` into a document now leaves `привет ` behind. The menu bar carries the
  current layout and the switches behind it, and the settings window is the one Windows
  already had: it moved out of the Windows frontend and takes each platform's answers as
  an object, so neither system keeps a private copy of the wording.
- Deliver a withheld Enter or Tab on macOS without the caution Windows needs. An event
  tap may delete the key it is given, so the key is genuinely withheld rather than raced;
  the whole difficulty that shaped 0.25.2 and 0.25.3 does not arise there.
- Ask for the keyboard permission instead of starting without it. macOS grants nothing on
  request, so KeySwitch shows the system's own dialog, opens the pane where the switch
  lives, and waits: the moment the permission is given it carries on, with no relaunch. A
  program that looks alive and corrects nothing is the hardest fault to report, so the
  engine is not built at all until the permission is there.
- Sign the macOS application with a Developer ID and carry one entitlement with it. The
  hardened runtime that notarization requires forbids unsigned executable memory, and
  Python's foreign-function layer builds its call thunks there; without the entitlement
  the program does not fail, it hangs before printing anything.

## 0.25.3 — 2026-09-18

- Forget the keys a window change left held. A key still down when the focus moves
  reports its release to the window that took over, and often to nobody the hook can
  see, so the press sits in the engine's books until the stale timer drops it three
  seconds later. A withheld Enter gives up after two, so it was thrown away while
  waiting for a key that would never come up - the cause behind the lost Enter presses
  that 0.25.2 worked around at the deadline. The press is now forgotten at the focus
  change itself, the moment it stops meaning anything; a key that really is still down
  loses nothing, because its release simply finds nothing to clear. The technical log
  names the keycodes released this way.

## 0.25.2 — 2026-09-18

- Deliver a withheld Enter or Tab that was waiting behind a key whose release was never
  seen. The engine holds the key so the corrected word is submitted rather than the
  wrong one, and it waits for every key to come up first; a press whose release is lost
  is only forgotten after three seconds, while the action gave up after two, so the
  keystroke was dropped one second before the obstacle would have cleared itself. On a
  Windows session that cost 16 Enter presses, and the user saw a keyboard whose Enter
  had stopped working until KeySwitch was closed. A key already held when the Enter
  arrived and still held at the deadline is now forgotten and the key goes through; the
  cautious answer is kept where it belongs - when the Enter's own release was never
  seen, or when a key pressed after it is still down.

## 0.25.1 — 2026-09-18

- Let an erase cancel the hold a caret move puts on the next word. The rule exists
  because nobody knows what stands in front of a caret that was moved into finished
  text; a user who then rubs that text out has answered the question, and an editor
  emptied with Home, Shift+End and BackSpace is the commonest way to ask it. Without
  this, the word typed after clearing a field was left in the layout it was typed in.

## 0.25.0 — 2026-09-18

- Keep the context-v1 + prefix-v1 pair. The context-v3 + prefix-v2 candidate
  `context-v3-d13d10b579b3` + `prefix-v2-1988a5741fe6` passed its sealed evaluation on
  512 rows of Tatoeba sentences and the Fedora Rawhide package index, restoring 228 of
  252 wrongly typed rows against 210 for the shipped pair and corrupting fewer correct
  rows in both settings modes. The end-to-end tests then found what those aggregates
  cannot show: three words of the curated short-word table (`мы`, `вы`, `if`) are
  offered as a suggestion instead of being switched. The release ships the proven pair;
  the candidate waits for the rule that decides those words to be repaired.
- Choose the serving threshold inside a band the pinned cases define instead of by the
  calibration counts alone. The counts are nearly flat across the interval that matters
  while the two kinds of error are not, so the band names both ends: below it a command
  name wins over an ordinary word (`лут` became the command `ken`), above it a plain
  word typed in the wrong layout is left alone (`кот` stayed `rjn` when the user
  paused). This decides which model is served, not how one is judged.
- Leave the version literal out of the fingerprints a model receipt carries, and check
  the shape of that one module instead: a docstring and one string assignment, nothing
  else. Every release rewrites the version by construction, so pinning it tied a model's
  evidence to the release number it was sealed under - a pair could not ship in a later
  version without spending a sealed test on a string.
- Decide a word once more when the pause arrives and the next word never did. The engine
  postpones a short word whose neighbour should settle its direction; if the neighbour
  never comes, the postponement used to end in silence and the word stood as typed.
- Convert a lone `z`, `f`, `b`, `c`, `d`, `r`, `e` or `j` at the start of a message
  the moment the space is typed, instead of holding it until the next word arrives.
  Those eight keys carry the eight one-letter Russian words, and a message that opens
  with one used to sit in the wrong layout until something followed it - or until it
  was sent. The letter is also taught to the models now, so a later pair decides it
  rather than inheriting the rule.
- Decide command names that carry digits by the models instead of leaving them out of
  the analysis. `зь2` becomes `pm2`, and `pm2` typed as itself stays, which the blanket
  exemption for code-like tokens could not tell apart.
- Drop 467 two-letter forms from the Russian lexicon supplement. Every real two-letter
  Russian word is in the onboard vocabulary already, and what the frequency list added
  at that length was subtitle noise - `зь`, `пм`, `ср`, `фы` - each of which disguised
  a short Latin command as a Russian word.
- Leave the word that follows an arrow key, `Home` or `Page Up` alone. The caret then
  sits where the program has not watched anything being typed, and it is usually moved
  back into existing text to finish or fix a word; analysing that word as the opening
  of an empty field is the one reading it is least likely to have. `Pause` still
  converts it by hand, the new setting turns the behaviour off, and when the active
  field can be read the real text before the caret is used instead.
- Register the packaged executable in the Windows startup list even when the running
  build reports an interpreter as its own program. The startup entry could end up
  pointing at `python.exe`, where Windows shows the entry as "Python" with no
  publisher and starting it does not start KeySwitch. The command is now taken from
  the installed layout - `KeySwitch.exe` beside the package directory - and only a
  source checkout, which has no executable there, keeps the interpreter command.
- Report the startup state in the diagnostics window, not only in
  `KeySwitch.exe --diagnose`: the command that is registered, whether Windows blocks
  it and whether its target still exists. That is the report people copy when
  autostart does not work.
- Make the public receipt verifier ask for what the gate policy it publishes says. Two
  of its checks still demanded no calibration error and no corrupted row at all, a rule
  the policy replaced with a measured balance against the installed pair; a verifier
  stricter than the policy it prints refuses the candidates that policy accepts, and
  does it without saying so.

## 0.24.0 — 2026-09-17

- Keep the context-v1 + prefix-v1 pair. The schema-3 candidate
  `context-v3-adc0a5782e2d` + `prefix-v2-d1ee002d9ab2` passed its sealed evaluation on
  treebank text (no corrupted rows against 7-28, 301 of 301 preserved) and then, with an
  authored expectation changed for it, fell short on a second sealed evaluation built
  from Tatoeba sentences and the Ubuntu package index by two to three restorations
  out of 247. The gates are not lowered; the pair stays a candidate, and the release
  ships the runtime changes below on the proven pair. The engine, the prefix gate and
  the Windows validator can now install a later-schema pair once one is accepted.
- Rewrite a Telegram quote as `@` on the keystroke instead of after the idle pause.
  A mention is typed as `@` and the nickname straight after, so waiting a second
  before the `@` appeared defeated the point. Pressing the same key again now
  writes the two quotes after all and returns the layout, which is what a user
  who meant a quotation does.
- A word may no longer be replaced by something that is not a word. Six Russian
  letters sit on punctuation keys, so the other reading of a mistyped `рукх` was
  `her[`, and the character models, scoring the letters alone, could prefer it.
  The shared automatic decision now refuses a replacement that spells punctuation
  for a source that spelt only letters; the opposite direction, `[jhjij` to
  `хорошо`, is untouched. With that in place the wider unknown-word recognition is
  on by default: on the frozen prefix population it now changes no correctly typed
  row that the default did not, where before it changed one more.
- Convert a lone letter at the start of a message. `z` and `b` typed in the
  English layout are `я` and `и`, but the single-letter rule required a Russian
  word before them, so the first word of a message never converted. In the
  Russian training treebank 14% of sentences open with one of the curated
  single-letter words; in the English one no sentence opens with a lone
  f/b/c/d/r/e/j/z, while inside English sentences those letters do occur. So the
  letter converts with no previous word and still stays after an English one. A
  user who keeps typing without a pause makes that immediate correction abort as
  unsafe; the letter then waits for its next word and is decided with it. The rule
  is explicit for the new context model as well, where the other curated short-word
  rules are the model's to weigh: the corpus holds too few examples per letter for
  weights to learn what the treebank counts state outright.
- Let an accepted prefix model of the second schema be installed. The engine
  loads the installed artifact through the schema-aware loader, the prefix gate
  accepts a later schema by the context-action pair receipt instead of the
  prefix-v1 evidence, and the Windows validator compares the bundled model with
  the artifact the gate accepted rather than with the prefix-v1 seal. The frozen
  prefix-v1 module and its evidence are untouched.
- Explain the two recognition settings in plain words: what the wider recognition
  decides and what it protects against, and why the early layout switch is off by
  default with the numbers from the independent evaluation.

## 0.23.1 — 2026-09-16

- Publish what 0.23.0 could not. Its tag exists, but the release job stopped at the
  Windows coverage gate: the new autostart diagnosis has a branch that only runs
  where the registry is unreachable, which on Windows is never, so the gate counted
  it as untested. The branch now has its own test on both platforms, and nothing
  else in the release changed.

## 0.23.0 — 2026-09-16

- Stop converting correctly typed Russian words that the shipped lexicon does not
  know. The packaged supplement of 199,680 Russian forms is now part of the
  lexicon the engine serves (`LanguageModel.load(locale, supplement_words(locale))`),
  not just of the training pipeline. Five of the six disclosed regressions of the
  installed model pair are gone with the same weights: `гифку`, `флуд`, the chat
  sequences and the code-editor comment keep their spelling. The sixth, an
  isolated word that neither the onboard lexicon nor the supplement knows (`дюп`),
  is still converted and stays in the suite as a disclosed expected failure.
  The authored sequence tests now load exactly what the product loads, so a
  lexicon change can no longer look better in the tests than it is for a user.
- Turn the early layout switch off by default. On the development population it
  corrupts 13 correctly typed words out of 256 while restoring 116 of 229 wrong
  ones; without it the same pair corrupts 4 and restores 109. Corrupting text the
  user typed correctly is the worse failure, and the completed-word decision
  recovers most of what the early switch was restoring. The feature stays one
  switch away in the settings, and its description now says why it is off.
- Report the Windows startup entry honestly. Task Manager's Startup tab and
  Settings keep an approval byte per `Run` value under
  `Explorer\StartupApproved\Run`; a value disabled there is skipped at every
  logon however often it is rewritten, and KeySwitch rewrote it at every launch
  while reporting autostart as enabled. The autostart manager now reads that
  record and the command's target: `enabled()` answers whether the next logon
  will really start KeySwitch, `--diagnose` prints the command, the block and a
  missing target, and the settings window explains both cases. Toggling the
  switch in KeySwitch clears a Windows block, while the automatic sync at every
  launch no longer overrules a choice the user made in Windows.
- Read the active field by default. This is what gives the context model the
  text actually around the caret instead of the engine's own recollection, which
  is the evidence the model was built to use. It reads through the operating
  system's accessibility interface, recognised protected fields are skipped, and
  the switch is one click away for anyone who would rather it stayed off.
  The wider unknown-word recognition stays off, now with a measurement behind
  that: it is not model evidence but a lower bar for the character-level
  fallback, and on the frozen prefix population it changed one more correctly
  typed row in every profile while restoring nothing extra (11 changed rows
  against 12, 127 and 128 restorations either way); on 490 development sequences
  it changed no outcome at all.
- Add application quirks: rules about one application's own syntax rather than
  about language, each its own setting under a new "Особенности программ"
  section in both interfaces. The first one is Telegram: a quote typed in the
  Russian layout and left alone becomes the `@` of a mention after the same idle
  pause the completed-word decision uses, because `@name` is how Telegram
  addresses somebody and the quote sits on that very key. Two quotes in a row
  stay quotes, so does a quote the user kept typing after, another application is
  untouched, and the undo key puts the quote back.
- Make the sequence protocol's `early_off` control mode run the engine's idle
  callbacks like the default mode. Without them a document that ends without a
  boundary key never reached the completed-word decision at all, so the control
  measured the early switch alone for every single-token document: 0 of 116
  technical rows restored, against 97 to 112 once the callbacks run. Gates and
  thresholds are unchanged; the audited protocol digest is updated and the three
  consumed sealed tests are unaffected by it.

## 0.22.0 — 2026-09-15

- Publish everything since 0.20.0. The 0.21.0 section below was tagged but its
  release job never produced assets, so this is the first published release
  that carries those changes: the v23 layout-intent seal
  (`intent-v1-b2a2ec8caa8d`), the frozen Hunspell inputs, the environment
  probe and the orthotactic gating rules.
- Re-fit the completed-word context policy against the v23 intent baseline:
  `context-v1-a24683995ca4`, artifact SHA-256
  `121e32d42939a9be6c9e6837bb7c4a5939778fcbf0c12b248e168225dba15f47`. Same
  author-written scenarios, same gates: 36,618 synthetic rows, 16,539 of 17,658
  desired conversions restored, 0 false conversions, against 13,905 restored by
  the detector alone. Its report pins the runtime module it was evaluated with;
  after the schema-3 work below changed that module, the pin was re-established
  by replaying the training (`tools/train_context_model.py`) and checking that
  the artifact came back byte for byte, not by editing the digest.
- Ship the same prefix, boundary and orthotactic weights as before
  (`prefix-v1-2f0c54bf546b`, `boundary-v2-3b2b1af6693e`,
  `ortho-v1-bdb915e4f06f`) and re-verify their frozen evidence against this
  engine instead of retraining them on CI. `tools/verify_lexical_compatibility.py`
  attests that the lexical inputs the prefix and boundary corpora consumed are
  unchanged and that the frozen corpus, candidate, seal and report bytes match
  reviewed digests; `tools/verify_prefix_model.py --verify-frozen` and
  `tools/verify_boundary_v2.py --verify-frozen` check the numeric regressions;
  the engine replays were refreshed on the current runtime and pin the packaged
  intent model (`tools/auxiliary_runtime_evidence.py`): boundary-v2 18 of 18
  sequences exact with no correct word changed, prefix-v1 128 of 128 desired
  restorations with no length mismatch. The rejected context-v2 keeps its
  numeric history behind `tools/verify_context_v2.py --verify-frozen` and
  `tools/verify_context_v2_history.py`; `tools/verify_context_model.py` is the
  single active-model gate and picks the replay by feature schema. The
  strict-report verifier refuses a report that lacks a required gate even when
  every remaining gate passes.
- One automatic word decision for the engine and the training tools.
  `src/keyswitch/word_decision.py` (`automatic_word_decision`) is what the
  engine calls for every completed word, and
  `context_policy.evidence_for_decision` builds the context evidence the
  engine, the trainer and the evaluator all see. Two earlier defects came from
  corpora that mirrored the engine imperfectly; the tools now call the
  engine's own functions.
- Teach the context runtime feature schema 3 without installing it. The loader
  accepts schema-3 artifacts (`context-v3-…`), `ContextModel` carries the
  runtime masks a schema-3 model is calibrated with, the policy passes the
  boundary character and the origin of the following text, and the engine
  re-decides a waiting word against its planned next word for schema-3 models
  only. Every schema-3 branch is inert for the installed schema-2 weights,
  which the frozen engine replays above confirm. `tests/disclosed_regressions.py`
  marks six authored regressions of the installed pair as expected failures;
  they become hard assertions the moment a schema-3 model is installed.
- Package two lexica for the research features: `resources/identifiers.json`
  (14,160 command names from Debian trixie main, read through
  `identifier_lexicon.py`; evidence for schema-3 features only) and
  `resources/lexicon-supplement-ru_RU.json` (27,209 Russian forms from the
  OpenSubtitles 2018 frequency list that the onboard `ru_RU.lm` lacks; read by
  `tools/reference_lexicon.py` for training and evaluation only). The engine
  and the early switch keep the certified onboard lexicon: the shipped models
  were measured on it, and their frozen evidence pins it.
- Move prefix feature schema two into `src/keyswitch/prefix_schema.py`.
  `prefix_model.py` is pinned byte for byte by the prefix-v1 corpus, seal and
  compatibility gate, so the second schema (characters of the observed prefix)
  and the schema-aware loader live beside it; the engine keeps loading the
  installed artifact through the frozen module, which still refuses a
  schema-two artifact.
- Research that did not ship, recorded so it is not mistaken for shipped work:
  a context action classifier (schema 3, `model/context_v3/`) and a schema-two
  prefix model (`model/prefix_v2/`), trained on physical-key sequences with a
  natural lookahead curriculum, a test-only holdout frozen from UD Russian-GSD,
  UD English-GUM and the Debian sid Contents index
  (`tools/freeze_context_action_holdout.py`), and a joint acceptance protocol
  with one sealed test per pair. The best pair passed every development and
  calibration gate and failed the sealed test twice, by two rows each time
  (corpus v4: net restorations below the baseline; corpus v5: two corrupted
  correct words in the portable early-off mode). Nothing from it is installed.
- Pin line endings for every file whose digest enters a model receipt,
  including the frozen Hunspell dictionaries and the runtime and test harness
  the action replay hashes, so a Windows checkout cannot invalidate a model on
  one platform alone. The Windows packaging validator now reads the active
  context verifier's identity and the v23 pre-seal receipt.

## 0.21.0 — unpublished development, 2026-09-11

These changes were tagged but did not produce a published release. They remain
part of the work following the published 0.20.0 release.

- Seal the layout-intent model against what the toolchain **computes**, not
  what it calls itself. The sealed candidate hash used to cover seven strings
  naming the build machine - `python_build`, `libc`, `machine` and four more -
  so when an `apt upgrade` rebuilt python3.14 without changing the language
  version, the new build date moved the candidate hash and the release replay
  was refused, while every weight, threshold and calibration constant
  reproduced byte for byte. The name had changed and the results had not, and
  the seal could not tell the difference. Those strings now live in
  `model/intent_v1/build-environment.json`, and `manifest.toolchain` carries
  code and config digests only. Nothing is given up: the candidate hash already
  covers the weights, so an interpreter that computes differently is still
  refused - on the weights, which is the honest ground.
- Add `tools/environment_probe.py`, which measures the primitives the trainer
  actually depends on and reduces each to a digest: the FTRL update as the
  trainer writes it, exactly the libm functions it calls, summation order,
  float text round-trips, an exhaustive walk of all 1,114,112 Unicode code
  points, the FNV mixing loop, sort stability, integer arithmetic and the
  Mersenne Twister stream. The probe never votes on identity - its readings are
  provenance and its file is certified, so it cannot be weakened unnoticed -
  but it turns "the replay differs" into "libm moved, here is the cell". A
  one-ULP change to `sqrt` moves exactly `float_arithmetic` and `libm`; a
  changed `NFC` moves exactly `unicode`.
- Consume the sealed test's *answer* once, not just its ticket. Removing the
  environment from the identity gave up a side effect: a second look from
  another machine used to be refused before a sealed row was read.
  `model/intent_v1/seal-outcome-v23.json` now records the digest of the sealed
  sections unconditionally - before the gates are computed, before publication,
  before a metric reaches any file - so a rerun that computes a different
  answer stops without printing one. A failing run consumes the answer too,
  which is the point: it cannot be repeated with a tweak until the numbers
  look nicer.
- Freeze the Hunspell dictionaries into `model/intent_v1/sources/hunspell/`.
  The evaluation derives its lexical populations from them and pins the
  resulting corpus digests, so `apt upgrade hunspell-ru` failed the release
  without changing a single weight - training never consults a dictionary at
  all. A dictionary is an input to the evaluation, and this repository already
  freezes its other lexical inputs beside it. The frozen bytes are identical to
  the system ones today, so no corpus digest moved.
- Rotate the sealed split namespace to `keyswitch:intent-v23:physical-signature`
  and accept the candidate `intent-v1-b2a2ec8caa8d` with artifact SHA-256
  `47f86818c4c1243daeabfafd50d03dd9884aa3973bb546191afe02c4092a3f4d`. The
  certified toolchain changed, so the splits are re-cut and the sealed test is
  one this candidate has never been evaluated against.
- Stop the release checklist from claiming a byte-identical replay it never
  ran. `--replays 0` left the phase status at "running", which the runner
  records as "passed", and the checklist printed "Official and replay outputs
  are byte-identical: passed" after running no replay at all. A skipped phase
  now reads `NOT PROVEN`.

- Never consult the orthotactic model for a token the dictionary of the current
  layout already knows. `руку` is an ordinary Russian word whose keys spell the
  ordinary English word `here`; no character model can separate them, and asking
  it to try cost a threshold high enough to silence real commands. This is
  structural rather than statistical: no dictionary word is converted by this
  route at all.
- Never consult it for punctuation caught between letters either. `и"ю` is a
  quotation mark between two letters, not Russian written badly, and such
  fragments were setting thresholds. A hyphen or an apostrophe inside a token is
  a different matter — the engine joins those to the word before it tests for a
  boundary — so `Я-то`, `из-за` and `don't` keep their conversions.
- Add a measurement pipeline for the orthotactic model under `model/ortho_v2/`
  and `tools/ortho_v2_*`, with the evidence it produced. The weights ship
  unchanged: no candidate built on it beat `ortho-v1-bdb915e4f06f` under honest
  calibration, and `tools/verify_ortho_v2.py` fails closed if one is ever
  installed without doing so.
- Record what that pipeline found, because each item was a defect in how the
  model was measured rather than in the model. The corpus disagreed with the
  engine about which token reaches a model — a key that writes punctuation in the
  layout being typed ends the word, a hyphen does not, nothing is trimmed from
  the front — and nine percent of the population went unmeasured. The Russian
  layout puts the full stop and the comma on the key the US layout writes as `/`,
  which the layout table does not model, so 16.9% of Russian tokens were read
  back as words nobody typed: `Пф,` as `пфб`. The dictionary refusal was measured
  against the frequency list while the runtime also asks Hunspell, so ordinary
  Russian words became evidence against conversion.
- Freeze, for replay, the dictionary verdict for every token the corpus can
  present and the sentence-level check on whether a token's language label can be
  trusted at all. Both need a speller, and a replay cannot call one and get the
  same answer on two machines.
- Record the seven separations that were tried and rejected in
  `model/ortho_v2/development-history/rejected-separations.json`, with the
  numbers. The last of them is the important one: discounting labels the corpus
  cannot vouch for looked like two free points of accuracy and turned `гифка`
  into `ubarf` and `Ютуб` into `Юne,`. Excluding a label does not make the token
  safe to convert; it only hides it from the metric.
- Document a defect of the shipped model found while measuring it: `флуд`, `лут`
  and `дюп` are converted although they are ordinary Russian. They are in neither
  the frequency list nor Hunspell, so the dictionary refusal does not reach them,
  and raising the threshold to cover them costs more conversions than it saves.
- Bind the orthotactic artifact into the context engine replay evidence, which
  compared two models without recording which orthotactic weights were loaded and
  so could drift silently.

## 0.20.0 — 2026-09-09

- Add a counted orthotactic model over the physical key sequence. Because the
  us/ru map is a bijection, one key sequence has exactly two readings, so the
  likelihood ratio of two character models answers "was the layout wrong?"
  without asking whether the token is a word. A counted case channel closes the
  abbreviation reading that the ratio alone leaves open. It only licenses a
  conversion where the detector abstained, never vetoes one, and never overrides
  an explicit rule. Original sentence-group test: 0 false conversions on 23,137
  negatives, 96.7% recall. Token-family overlap with training means this is not
  an independent physical-family test; see the corrected
  [scope](model/ortho_v1/README.md). The lowercased lexicon stress track reports
  its residue openly.

## 0.19.1 — 2026-09-08

- Force LF for the short-word policy source, whose digest joined the context
  model provenance in 0.19.0. A Windows checkout converted it to CRLF, so the
  packaging gate rejected an unchanged file and no Windows artifact was ever
  published for that version. Every other provenance path was already pinned.
- Fail on any platform when a file hashed into model provenance is not pinned
  against end-of-line conversion. The check discovers hashed files from the
  recorded evidence as well as from code, so a future provenance entry cannot
  reintroduce a mismatch that only a Windows checkout can see.

## 0.19.0 — 2026-09-08

- Retrain the completed-word context policy on a corpus that covers what the
  engine actually sends it: out-of-lexicon technical terms, dotfiles, Russian
  and English jargon and misspellings, the word after a literal `/`, every
  application with the `unknown` field role reported when the field is not
  read, and the curated short-word override the engine applies before the
  model. Select the epoch by the development action metric under a
  zero-false-conversion budget instead of weighted log-loss, which stopped
  before the model reached the unchanged 0.985 serving threshold. Score a new
  independent holdout; keep the rejected candidates as development evidence.
- Analyse the word after a literal `/` head (`bild/c,jhrb`, chat `/c,jhrb`) in
  the contextual assist mode instead of treating the whole token as code; the
  head is never replaced, a head that may itself be a wrong-layout word abstains,
  and manual Pause still converts the whole token. Record `literal_head` in
  `word_evaluation`.
- Keep a curated short-word exception from being cancelled by a probabilistic
  `keep` or an under-confident `convert`; `wait` still delays it. Record the
  decision source separately.

## 0.18.0 — 2026-09-07

- Train and activate a separately sealed boundary-v2 ranker for completed-token
  spans. Preserve internal EN/RU punctuation keys until continuation, a hard
  boundary or idle; keep literal suffixes and abstain on uncertain segmentation.
  Retain the existing intent/context/prefix weights and rejected boundary-v1 evidence.
- Cancel stale contextual lookahead when accepting manual Pause, including
  commands still waiting for physical key releases.
- Retry transient field-reader failures at bounded 5/15/60-second intervals;
  record recovery state without exception contents and do not retry missing
  dependencies, explicit access denial or failed provider cleanup.
- Add learned-model, exact-text, undo, Enter/Tab and native X11 regressions;
  bind package contents to the accepted weights and reproducible evidence.
- Share a portal-free isolated GUI test runner across CI and release checks.
  Disable GTK4 portals only in test processes, without sudo or system changes,
  and preserve real accessibility tests.

## 0.17.2 — 2026-09-07

- Record only known non-default settings in versioned diagnostic snapshots;
  log changes and resets explicitly, summarize private collections without
  their contents, and refresh the snapshot when diagnostics are re-enabled.
- Correlate short-word context waits, cancellations, manual conversions and
  observed edits without adding printable keystrokes or adjacent field text
  to the new events. Distinguish baseline decisions from contextual decisions.
- Report safe accessibility-provider failure categories and initialization/read
  stages without exception contents; retain the existing reader retry behavior.
- Clarify diagnostics and their limits, add privacy and input-sequence regressions,
  and archive previous engine evidence while retaining model weights and results.
- Name GitHub Actions runs by KeySwitch tests/release or LogCourier purpose,
  independently of the triggering commit title. This is not a LogCourier release.

## 0.17.1 — 2026-09-07

- Fix Windows package verification failing while printing Cyrillic prefix-model
  report examples to a legacy-encoded stdout. Emit lossless ASCII-safe JSON;
  preserve validation gates, model weights and application behavior.
- Add real CLI regression checks for cp1252, ASCII and UTF-8 output, including
  exact report round-tripping. Include the mid-word model and settings changes
  from 0.17.0, whose cross-platform release publication was blocked by this error.

## 0.17.0 — 2026-09-07

- Train and independently evaluate a separate EN/RU prefix action model for
  mid-word switching with contextual assist enabled; preserve completed-word
  weights, personal intent and execution guards. Keep uncertain prefixes intact.
- Recheck prefix decisions, field identity, exclusions and settings after key
  rollover; preserve exact continuation, spaces, undo and correction confidence.
- Add sealed prefix data, reproducible training, explicit false-intervention
  metrics and exact-text engine replay with package promotion checks.
- Clarify Windows/Linux settings for the separate word and prefix models,
  context-disabled fallback and the trained 4–12 character prefix range;
  preserve saved choices and default values.
- Update LogCourier sources to detect KeySwitch version boundaries, publish
  version markers and select current-version logs by default when retrieving
  them. Keep older logs explicitly accessible; its installer release is separate.

## 0.16.2 — 2026-09-06

- Preserve phrase context, current-word continuation and manual conversion
  eligibility when input replay contains only confirmed key releases.
- Bound pending manual corrections and undo operations by a release timeout;
  report a safe cancellation instead of hanging or changing layout on a
  repeated Pause without new text. Do not infer a physical key-up from time alone.
- Attribute contextual decisions separately from baseline decisions in
  diagnostics, including unsupported/shadow fallbacks and field-reader status.
- Add reproducible engine-only regression refreshes with archived prior
  reports; retain the shipping model and the rejected candidate unchanged.
- Preserve literal punctuation in its original layout during correction undo
  on both backends, and support a bounded punctuation tail before a boundary.
- Add experimental delayed word segmentation and a separately trained public
  corpus boundary ranker. Reject the first candidate: one wrong segmentation
  and excessive abstention on the sealed test. Do not install its weights or
  activate delayed segmentation by default. Add exact text/action regressions,
  reproducible training and guards against accidental rejected-model packaging.

## 0.16.1 — 2026-09-05

- Synchronize Russian/English user guides, architecture, model instructions,
  Linux manual and settings descriptions with current context-policy behavior.
  Clarify log retention, password/input-verification limits, KSLM versus context
  evidence, and the separate CI/release checks. Add documentation navigation,
  troubleshooting and release-recovery guides; leave model weights and defaults unchanged.

## 0.16.0 — 2026-09-05

- Add a frozen CC0 English/Russian phrase corpus with source/near-duplicate
  grouping, separate development/calibration/test partitions, a focus-lexical
  holdout and an unused reserve. Include spelling-error keep interventions
  and separately authored technical safety cases without using private logs.
- Train and seal a larger context candidate with a parity-tested training-only
  native optimizer and fixed portable/Hunspell lexical evidence. Replay its
  weights and independent reports byte-for-byte in CI.
- Compare the candidate with the shipping model through contextual decisions
  and visible-editor engine replay. Reject it for runtime promotion because
  fewer false conversions came with substantially more missed corrections.
  Keep shipping model weights, correction behavior and user defaults unchanged.
- Gate both native packages against accidental activation of the rejected
  candidate; publish the corpus, failed experiment and limitations for review.

## 0.15.0 — 2026-09-05

- Check native AT-SPI initialization before field access and remember startup
  failure for the process lifetime, avoiding libatspi's fatal missing-bus path.
  Cover unavailable-bus startup and reader recreation with a native subprocess
  regression test, isolate parallel accessibility test sessions, and document
  the initial context corpus's limited diversity.
- Add a local, trained four-action contextual policy (keep/convert/wait/suggest),
  app/field evidence, bounded RAM-only phrase context, assist/shadow/off settings
  and redacted decision diagnostics. The initial quality evidence is synthetic,
  not a claim of general language understanding or real-world error rates.
- Resolve a waiting short word with its immediately following word while
  preserving the space, physical stroke order and joint undo. Explicit user
  rules, exclusions and input-integrity guards remain above model decisions.
- Add opt-in UI Automation/AT-SPI caret context without clipboard access,
  detected-password/selection guards and exact field/suffix revalidation.
- Disable prefix replacement in contextual assist mode; retain it in legacy
  and shadow modes. Add reproducible training, token-family holdout evidence,
  artifact provenance gates and context-specific regression tests.
- Resolve X11 common-key group fallback through XKB instead of treating the
  Russian-layout space as an empty character. Log rejected unrepresentable
  replacement plans even when the current word buffer has already been cleared.

## 0.14.1 — 2026-09-05

- Windows native E2E waits for real keyboard-driven field clearing before
  asserting the result, using layout-independent Home/Shift+End/Backspace.
  Diagnostics use UTF-8 and always close the test window;
  watchdogs turn an unhandled GUI stall into a bounded failure with tracebacks.
- This release includes the input-integrity and correct-before-Enter changes
  from 0.14.0, whose installer publication was stopped by the E2E harness defect.

## 0.14.0 — 2026-09-05

- Input integrity audit and an EN/RU regression matrix covering punctuation,
  whitespace, identifiers, Unicode, focus, submission and manual correction.
- Pending replacements are cancelled after unsafe queued input, backspacing,
  pointer activity or focus changes. Undo cannot rewrite an old word after the
  text or caret changes. Early and late-prefix corrections wait for key-up.
- Windows intercepts Enter, Numpad Enter and Tab before delivery: correct the
  word first, then send the action exactly once. Subsequent input stays ordered,
  including a second queued message. Failures, focus changes and missing key-up
  cancel the action. Shift/Ctrl/Alt shortcuts are not intercepted. X11 leaves
  these already delivered actions alone; its trigger controls remain disabled.
- Windows prompt answers suppress key autorepeat through release. Shift+Enter
  remains an application action. Held input uses a separate replay marker and
  is released on every exit path; partial SendInput errors include event counts.
- Preserve internal hyphens/apostrophes, leading digits and identifier markers;
  support Unicode whitespace boundaries and reject unsafe multi-character input.
  Replay letter case using each stroke's Caps Lock state.
- Explicit learned short-word rules are no longer hidden by minimum length.
- Continue tracking the entire word after a boundary-free correction, so
  subsequent typing, Backspace and Pause do not operate on a detached suffix.
- Diagnostics distinguish key presses from all keyboard events, include a
  correction id, and explicitly state that application text was not read back.
  README now explains that technical logs can contain uncorrected private text.
- Windows punctuation keys are named in the log the way X11 names them
  (`comma`, `period`, `apostrophe`, …) instead of the raw `VK_BC` codes.

## 0.13.0 — 2026-09-04

- A correction no longer collides with what is typed into it. The layout is
  switched first and the deletion and the replacement travel in one
  `SendInput` call, which Windows keeps together; keys that arrived after the
  word — typed before the engine got to it, or while it was replacing the
  text — are deleted with the word and typed again in the new layout, and
  keys pressed during the injection are held by the hook and typed last. On
  X11 the late keys are handled the same way; XRecord cannot withhold input,
  so nothing is held there. `correction_applied` reports `late_keys` and
  `held_keys`.
- `Pause` right after an automatic correction now records a rejection of that
  correction, exactly as the undo hotkey does, instead of teaching a rule for
  the way back: the log showed a false correction that had been fixed by hand
  twice and still fired a third time. Toggling a manual conversion back and
  forth with `Pause` no longer counts as confirmations: three toggles used to
  turn a typo into an active rule while the prompt had been dismissed.
- A short word found only in the other language's frequency list is left
  alone when it reads as ordinary text in the language it was typed in and the
  previous word does not favour the switch: `дев` after `на` was traded for
  `ltd`. The bar is the one the unknown-word branch already applies; it lives
  in the policy layer, the certified detector is unchanged.
- The most frequent Russian function words typed in the Latin layout are
  corrected at last: `yt`, `gj`, `yf` (`не`, `по`, `на`) on their own, `kb` and
  `nj` (`ли`, `то`) after a Russian word, and single letters `а`, `и`, `с`,
  `в`, `к`, `у`, `о`, `я` after a Russian word. A trusted short word never
  turns a key that is punctuation in one layout and a letter in the other into
  a word boundary, so `общих` is not cut into `о` and a comma.
- The maintenance page lists what local learning remembers: the typed word,
  what it becomes, the direction, the confirmations gathered and required, and
  the rejections made by undoing.
- The log names a correction that is superseded by a boundary or replaced by
  an undo, and reports the layout of KeySwitch's own window once per visit
  instead of on every poll — that line was fifteen percent of a session.

## 0.12.0 — 2026-09-04

- The key that answers the learning prompt no longer reaches the text as well.
  Enter used to confirm the rule *and* arrive in the editor underneath, which
  in a chat sends the half-written message; Esc had the same double life. The
  Windows hook now withholds an unmodified Enter, keypad Enter or Esc while the
  prompt is on screen — together with the matching key release, so no window
  sees a key-up without its key-down. The prompt still does not take the focus,
  so typing around it is unchanged, and once it is answered or its eight
  seconds run out the keys belong to the application again. Linux keeps passing
  them through: XRecord only observes and cannot withhold a key.
- The Windows end-to-end scenario proves that injected input actually reaches
  its field before it starts typing into it, and retries the activation a few
  times instead of failing ten seconds later with an empty field.

## 0.11.2 — 2026-09-04

- A correction records how much the user typed into it. `correction_applied`
  and `correction_failed` now carry `keys_during_injection` — the real
  keystrokes that arrived while the text was being replaced — next to
  `queued_events`, `replayed_strokes` and `boundary_replayed`. Nothing reads
  the text back from the application, so this is the signal that explains a
  replacement that came out with extra or missing characters while every step
  reported success.
- A correction that is scheduled but never runs is no longer silent. It waits
  for the release of the key that triggered it, and a shortcut, a caret move, a
  focus change or a second `Pause` in between used to cancel it without a
  trace; the log now records `pending_correction_dropped` with the reason, the
  word and the direction. `Pause` that has neither a word nor a second layout
  records `manual_conversion_impossible`.

## 0.11.1 — 2026-09-04

- The technical log now explains what local learning did with a word. Every
  `word_evaluation` carries a `learning` block — whether learning is on, the
  target and confirmation count of the rule for this word, the confirmations it
  still needs, the target a confirmed rule forces, and the rejections
  remembered after an undo. A rule with one confirmation out of two changes
  nothing yet, and until now such a line was indistinguishable from a word with
  no rule at all.
- The per-setting reset button now updates its control at once instead of
  waiting for the settings queue tick, so the value shown always matches the
  value stored.
- Writing a rule is an event of its own: `learning_rule_recorded` names the
  word, the direction, the confirmation count and whether the rule became
  active, and `learning_rejection_recorded` records an undo that blocks a
  correction. Confirming the prompt reports the resulting count as well.

## 0.11.0 — 2026-09-04

- Every page of the Windows settings window scrolls. A page taller than the
  window carries its own scrollbar and answers the wheel and PageUp/PageDown,
  instead of hiding the settings below the fold; the wheel over a number field
  or a drop-down scrolls the page rather than silently changing the value.
  Descriptions wrap to the width the column really has, so the pages survive a
  narrow window too.
- A setting that differs from its shipped default is marked the way an editor
  marks an edited line: an accent bar beside it, an accented title and a
  "Сброс" button that restores that one value. The gutters holding them are
  reserved, so nothing moves as the markers appear. Setting rows also share
  the page background now instead of the grey band the platform theme drew
  behind them.
- A digit or a symbol typed inside a word no longer throws the word away.
  `зь2` used to leave an empty buffer, so `Pause` had nothing to convert and
  only switched the layout; it now becomes `pm2`. Automatic correction is
  unchanged — the detector still treats a token carrying a digit as code and
  never touches it on its own.
- Whenever the engine does drop an unfinished word — a shortcut, a caret move,
  a layout change mid-word, a focus change — the technical log records
  `word_discarded` with the reason, so a correction that never happened can be
  explained from the log instead of guessed at.
- The log file is installed on the root logger directly instead of through
  `logging.basicConfig`, which does nothing at all once anything else has
  configured logging first — and does it silently, leaving an empty
  `keyswitch.log` for a whole session. The maintenance page now states whether
  the journal is really being written and how large it is, and the same state
  is part of the diagnostics report.
- Every line of the technical log carries the version that wrote it, and each
  session opens with a banner naming the version, the platform and the
  rotation budget. A rotated file that outlives an update can no longer be
  read as if it came from the version installed now.

## 0.10.0 — 2026-09-04

- The log file rotates by the mode it is in: ordinary operation keeps 1 MB in
  3 files, and the diagnostics ("developer") log, which writes a line per
  evaluated word, keeps 5 MB in 6 files. Turning the diagnostics mode on now
  starts a fresh file, so the log attached to a report contains that session
  only; turning it off keeps what was recorded. Both platforms share one
  `keyswitch.logsetup` module instead of duplicating the handler.
- A button on the diagnostics page opens the folder that holds the log, in the
  file manager on Linux and in Explorer on Windows. The page also states the
  rotation budget.
- `tools/release.py` performs a release in one command: it propagates the
  version to every file that spells it, closes the changelog section, checks
  the release notes, runs the verification contour, commits, tags, pushes, and
  waits for the workflow and the published packages. Every step recognises the
  work it has already done, so a re-run after a failure continues where it
  stopped; anything that does not hold stops the run with a message naming the
  file to fix.

## 0.9.1 — 2026-09-03

- Windows keeps a keyboard layout per window, so the layout that arrived
  together with another window (Telegram → TeamViewer, an IDE → the browser)
  was logged as a manual switch and protected the next word from
  autocorrection. The engine now tracks the focused window and treats such a
  change as that window's own layout; a layout the engine selects itself also
  drops an older manual pick instead of reviving it minutes later.
- Windows of KeySwitch itself (settings, the learning prompt) never count as
  a layout change. The Windows learning prompt is shown as a non-activating
  popup: it no longer takes the caret away from the editor or swallows the
  next typed key. Enter and Esc still answer it through the global hook, and
  because the editor keeps the focus they now also reach the editor itself.
- Moving to another window drops the unfinished word and marks the last
  committed one stale, so a typing pause or `Pause` never rewrites text in
  the wrong window.
- Learning is offered only for something that reads as a word (at least two
  letters): a lone letter converted to punctuation (`б` → `,`) is neither
  offered nor counted towards an automatic rule.
- The undo hotkey pressed while an early-switched word is still being typed
  reverts that prefix instead of the previous correction and leaves the rest
  of the word alone (also with manual layout respect off). An early switch
  abandoned without a boundary (navigation key, another window) is still
  recorded in the history and can be undone.
- Early switching accepts prefixes typed on punctuation keys that are letters
  in the other layout (`nt,z` → `тебя`).
- Technical log: layout observations carry `focus_changed`; new events
  `focus_changed`, `layout_change_ignored` and `early_switch_undo_scheduled`;
  `manual_conversion_scheduled` reports `learnable`.

## 0.9.0 — 2026-09-03

- `Pause` converts only what was typed after the last word boundary: the
  unfinished word, layout-dependent symbols such as the Russian quote meant as
  `@`, or the last completed word while nothing else was typed after it;
  otherwise the key only switches the layout and protects the next word.
- Early layout switching: once a prefix (4 letters by default, configurable
  3–8) has no continuation in the current language and clearly continues in
  the other one, the layout is switched and the prefix rewritten as soon as
  the last letter's key is released (letters pressed before that release are
  absorbed). A letter that arrives in the old layout within 0.5 s is converted
  on its own;
  the finished word is recorded as one correction at the boundary.
  `detection.early_switch` and `detection.early_switch_min_length` settings,
  rows in both settings UIs and a slowly typed X11 E2E case.
- Configurable typing pause (`detection.pause_delay_seconds`, 0.3–5 s, default
  1.5). The engine wakes exactly when the delay elapses instead of on a 0.5 s
  grid, and key presses without a release older than 3 s no longer block pause
  correction forever.
- A change to the layout the engine itself just selected, observed within
  1.5 s, is no longer treated as a manual switch, so a correction, `Pause` or
  the menu action does not protect the following word by mistake; switching
  away from it stays manual. Only key presses (not releases) update the
  observed layout.
- Technical log: `word_evaluation` now carries `skipped_reason`, protection
  details, the context that was used, `idle_ms` and a shadow detector verdict
  for protected or disabled words; `correction_applied` records the mode,
  deleted characters, previous layout and injection time; new events for
  deferred pause corrections, pruned stale presses, early-switch evaluations,
  late strokes, layout switches without a word, learning prompt lifecycle and
  attributed layout changes; `setting_changed` includes scalar values.

## 0.8.0 — 2026-09-02

- Accept the v20 layout-intent candidate `intent-v1-6ece07f881ec`, the first
  certified under the compiled FTRL kernel and the multi-process evaluator.
  The trainer change altered the toolchain identity behind v15, so the split,
  registry, hard-negative source and holdout namespaces were rotated per
  candidate: v16, v17 and v19 failed the pre-sealed gate (zero-false-positive
  recall on their threshold splits 0.9479, 0.9458 and 0.9463 against the 0.956
  minimum; no registry was claimed), v18 passed its internal gates and holdout
  but was rejected by the `fallback_regression` strict gate (one model-introduced
  false positive on the 5,000-row sealed sample; `rejection-v18.json`), and v20
  passed everything. Freeze `unknown-typo-development-v20.json` (SHA-256
  `61e02546fb05c2502b2535c512b0e11fad13042d25b1f4f70cff621a4e35686f`), preseal
  `holdout-v20-preseal.json` with zero overlap against 288,869 sealed and
  10,000 development signatures, select epoch 45 of 49 on development with
  765,166 nonzero weights and 1,029,480 membership fingerprints. The
  independent strict report, SHA-256
  `01cc92bfc293019377019ecdcd965af11a61ac3da8cdf3837915459bf9f1d525`,
  passed all 30 gates: on the 60,000-negative model-blind holdout the ensemble
  produced 6 false positives (1 per trigger slice, Wilson upper endpoint
  0.000566269 against the 0.001 limit, none introduced by the model, 42
  fallback false positives prevented) with recall 0.944483; every ordinary
  sealed trigger shows 1 false positive among 21,338 negatives with recall
  0.954539 and Pause shows none with recall 0.946712. The published artifact
  has SHA-256
  `85deddb83e041f52622b794cf919770994d71a9f1c50af482be4f6574c4163cd`; the
  manifest and test-report SHA-256 values are
  `9c39b615ba90b94107be6bef0140ce9387e493bb6aae195f4a8d116021283da9` and
  `f3c44b42c96ce654042d17c822d92bd3202a9d1b12d6b28e34e394531a10fa94`. Two
  independent sequential retraining runs reproduced byte-identical KSLM,
  manifest and test-report files, and the strict evaluator re-run against the
  first replay passed all 30 gates with report SHA-256
  `5e77f44b857c9096cc306ce4de3232f81037df932d1d3b5c8ca01de8082404fc`.
- Add `tools/write_intent_rejection.py`, which writes `rejection-vN.json`
  from the manifest, registry and strict report so a rejected candidate's
  receipt cannot disagree with its evidence.
- Score rows on worker processes in the strict intent-model evaluator
  (`--workers`, default every available CPU). Model predictions, fallback
  comparisons and production-context profiles are pure per-row functions, so
  results are identical in any worker count; the context-invariant prediction
  cache is replayed in the parent from the recorded calls so its reported
  counters stay exactly those of a sequential run.
- Precompute the US/RU layout translation tables once and translate through
  `str.translate`. The mapping is unchanged character for character, but the
  runtime, trainer audits and evaluator no longer rebuild the dictionary on
  every call (about 20x faster per translation).
- Run the sequential FTRL-Proximal epochs of the layout-intent trainer in a
  compiled kernel. The C source is embedded in `tools/train_intent_model.py`,
  compiled with fused multiply-add disabled and called through `ctypes`; it
  mirrors `FTRLProximal.update` expression by expression, including the
  compensated float `sum()` of CPython 3.12+, and must reproduce the Python
  reference bit for bit on the first 4,096 real rows before the first epoch.
  `--ftrl-kernel auto|native|python` selects the loop; the bytes are identical
  and an epoch takes seconds instead of a minute.
- Let `packaging/build-deb.sh` reuse a strict intent-model report produced
  earlier in the same release contour instead of repeating the half-hour
  evaluation. `tools/verify_intent_strict_report.py` accepts the report only
  when every gate passed and every recorded hash of the artifact, config,
  frozen sources, model toolchain and preseal receipt still equals the current
  file; CI, the release pipeline and packaging share that single check.
- Run the Windows release job concurrently with the Linux job instead of
  after it, and make the release pipeline's `build-deb` phase depend on
  `model-strict` so one strict evaluation serves both.

## 0.7.0 — 2026-09-02

- Accept the v15 layout-intent candidate `intent-v1-bec1f1d3dceb` after the
  multiprocess trainer changed the toolchain identity behind v14. Rotate the
  split, registry, hard-negative source and holdout namespaces to v15, freeze
  the model-blind `unknown-typo-development-v15.json` (SHA-256
  `a0585bdbd21526434fc77effc64200075269d884321a702fa44bd8a9dc7f963c`) and
  preseal `holdout-v15-preseal.json` with zero overlap against 288,869 sealed
  and 10,000 development physical signatures. The trainer ran all 64 permitted
  epochs and selected epoch 64 with 765,205 nonzero weights and 1,031,416
  membership fingerprints. The independent strict report, SHA-256
  `82ff2b6f332369eea2e71eb2df4960a554a1aa9de9c31025c35bf15d4485c303`,
  passed all 30 gates: on the 60,000-negative model-blind holdout the
  production ensemble produced 12 false positives (2 per trigger slice, Wilson
  upper endpoint 0.000728996 against the 0.001 limit; 6 introduced by the model
  while 60 fallback false positives were prevented) with recall 0.96935, and
  every sealed per-trigger slice shows 2 false positives among 21,574
  negatives with recall 0.973 (Pause 0.968). The published artifact has SHA-256
  `7631b821bafc958364353a8a13de3abc23e922e51b589bd181075db55fa9e9dc`; the
  manifest and test-report SHA-256 values are
  `e0070e8e6813da4a8dde1a09eb2c1713f033d002a64216299cba3764032d82f7` and
  `05caf3828ff2724fc5f1d22ff2e28d9b31cd2d1bcfcceb64f934bb8bfe84480d`. Two
  independent sequential retraining runs reproduced byte-identical KSLM,
  manifest and test-report files, and the strict evaluator re-run against the
  first replay passed all 30 gates with report SHA-256
  `88f6704c845efd86b8c3ba924607bcdf972e915d0d7d6c75ff147e1d0099f23e`.
- Add `tools/release_pipeline.py`, an unattended Linux release pipeline that
  runs model provenance and reproducibility evidence, strict typing, coverage,
  detector gates, X11/tray E2E, the native Debian build, its verifier and the
  packaged E2E as one detached process. Phases form a dependency graph and run
  concurrently under a memory-aware scheduler; every run leaves a live
  `state.json` plus final `summary.json`/`SUMMARY.md` with the runbook
  checklist for later review.
- Pin the v15 registry, preseal receipt and frozen development source in
  `.gitattributes`, describe the v15 contract in the man page and pin
  `intent-v1-bec1f1d3dceb` in the Windows packaging contract test.
- Use every CPU available through process affinity by default while training
  the layout-intent model. Parallelize deterministic feature extraction,
  frozen-model epoch evaluation, calibration, threshold and sealed-test
  scoring; preserve canonical row order and provide `--workers N` for resource
  limits or single-process diagnostics.
- Preserve the maximized or snapped state of the active Windows application
  when the learning prompt closes. Return keyboard focus without issuing
  `SW_RESTORE`, and cover the maximized-window confirmation path in Win32 E2E.

## 0.6.1 — 2026-09-02

- Correct the reviewed Russian-layout `ша` to English `if` case independently
  of the configured minimum word length. Require an exact target lexicon hit
  and a 100x frequency advantage; keep other two-letter collisions behind the
  normal minimum-length guard to avoid new false positives.
- Give an explicit manual layout change absolute priority for the next complete
  word, including pause correction and previously learned automatic rules.
- Add opt-in structured technical decision logging to the Linux and Windows
  settings. Include model/session metadata, score and correction events, redact
  words from excluded applications, and rotate the 5 MiB log with three
  backups.

## 0.6.0 — 2026-09-01

- Accept the v14 layout-intent candidate after all 30 strict gates passed.
  Freeze training config schema 13, split/registry/source/holdout namespaces
  v14, a zero false-positive selection budget, and overall selection recall
  0.956. The independent model-blind holdout is disjoint from 288,891 base
  sealed and 10,000 development physical signatures. On 60,000 unknown-typo
  negatives the production ensemble introduced zero false positives; ordinary
  trigger recall is 0.95 and Pause recall is 0.9425. The complete strict report
  has SHA-256 `c4e72a3290801dab22236a2bc381f7ba97b99f0745a078dd410e973d55d8bf52`.
  The published `intent-v1-6bf96537c28f` artifact has SHA-256
  `b22706d95e6ac942e39cd16006f4ce9c4508d98566271f202d5855d528cf1b16`.
  Two independent full retraining runs reproduced byte-identical KSLM,
  manifest and test-report files; the manifest/report SHA-256 values are
  `33b55674f6454c0b45ad55fc704b9113b5e934404ea69577ce8d7949518d2822`
  and `84b01b68e9fa186f1791828520d1b4319b39d9e6ab261a5210844cd68ba4f01e`.
- Preserve two additional non-reusable audit decisions. V12 never evaluated
  external metrics because the evaluator constructed its base exclusion index
  after merging development and could not reproduce frozen development
  provenance; `rejection-v12.json` records the exact hashes. V13 fixed domain
  separation and evaluated the fresh holdout, but ordinary triggers produced
  4 false positives among 10,000 negatives and a 0.001028128 Wilson upper
  endpoint above the 0.001 limit; `rejection-v13.json` records the decision.
- Reject the internally passing v11 artifact after the signed strict evaluator
  failed before independent external-holdout scoring: its sealed-signature
  exclusion index did not support the frozen `hunspell-unknown-*` row family.
  Preserve exact candidate, artifact, registry, manifest, report and evaluator
  hashes in `rejection-v11.json`; validate those rows against their rendered
  physical signature instead of bypassing the proof. Rotate to training config
  schema 11, split/registry/holdout v12, and a new model-blind frozen
  `unknown-typo-development-v12.json`. The v12 preseal receipt fixes 288,875
  sealed plus 10,000 development exclusions with zero holdout overlap before
  any model is loaded or evaluated.
- Enforce `selection_maximum_false_positives_per_trigger` as one aggregate
  budget jointly allocated across EN-to-RU and RU-to-EN operating curves. Add a
  regression where each direction would individually spend one false positive
  and prove that the combined selection still spends at most one.
- Rotate the signed intent candidate to v11 after preserving the exact v10
  rejection. V10 deterministically selected a common calibrated-logit margin
  of 0.9938225471937638 and passed pre-seal, but independent sealed non-pause
  recall was 0.944410276 against the 0.95 minimum; its revealed sealed rows are
  not reused for tuning. Freeze the already model-blind unknown-typo
  development corpus as `unknown-typo-development-v11.json`, bind its bytes,
  expanded-corpus and physical-signature SHA-256 values plus Hunspell
  provenance, and partition each language's 5,000 signatures under a separate
  role namespace as 3,500/500/500/500 words across
  train/development/calibration/threshold with no test role. Re-expand and
  audit all 120,000 symmetric rows, rotate the split namespace and registry,
  and preseal a model-blind v11 holdout with zero overlap against 288,902
  sealed and 10,000 development signatures.
  Serialise
  KSLM decoding behind an exact cyclic-GC guard, restore the caller's GC state
  on every path, and retain the complete strict evaluator JSON beside native
  Debian build artifacts. Remove the post-model membership-coverage and
  target-language-score vetoes that reduced certified raw recall: after hard
  guards, the calibrated trigger/direction threshold is now the only
  statistical decision, while coverage and language scores remain diagnostics.

- Add a dynamic tray-menu language action on Linux and Windows: when `RU` is
  active it offers English, and when `EN` is active it offers Russian.
- Add an optional local linear intent model on top of the precision-first
  detector: context-invariant feature schema v5 with raw-token-only signed
  character 1–5-grams, direction, length and trigger, FTRL-Proximal offline training,
  independent EN→RU/RU→EN Platt calibration on a dedicated split, jointly
  selected exact calibrated-logit thresholds for every trigger and physical
  direction, and a checksum-validated bundled int16
  KSLM schema 4 artifact
  with sorted uint64 feature-membership fingerprints and deterministic
  fallback.
- Make KSLM the sole statistical decision after user, structural and
  source-known hard guards. Use the heuristic ensemble only for short tokens,
  a disabled model or a missing artifact, so a negative model decision cannot
  be bypassed by a second positive rule and a positive calibrated decision
  cannot be weakened by an unsigned secondary veto.
- Freeze the exact Onboard EN/RU training sources and original copyright
  evidence in the repository, verify their SHA-256 in training, CI and native
  packaging, and keep the complete KSLM container bounded to 14 MiB, its
  embedded manifest to 1 MiB, its payload to 12 MiB and exact membership to
  `2^20` fingerprints.
- Gate the bundled model in CI, native Debian and Windows packaging, expose its
  version/checksum or fallback state in diagnostics, and keep ordinary input
  offline and outside model training.
- Bundle the exact frozen EN/RU Onboard language models in the native Debian
  distribution as well as Windows, prefer them over mutable system models at
  runtime, and verify both installed files byte for byte.
- Harden Windows packaging with bounded artifact/config/manifest reads, exact
  config and `SHA256SUMS` binding for frozen or staged sources, a portable
  sealed-provenance replay before Nuitka, and exact model diagnosis both before
  archiving and after silent installation.
- Harden offline training with a 2,097,152-bucket vector, up to 64 deterministic
  FTRL epochs and exact train/serve feature parity. Feature schema v5 ignores
  context, every `WordScore` and every language-model field; short-lived
  context remains only in the deterministic fallback and is not counted twice
  by the classifier. Train-only character scorers are retained only as
  checked provenance and are never classifier inputs. Use the
  `keyswitch:intent-v12:physical-signature` split namespace and quarantine
  physical signatures across splits, languages and protected safety rows.
- Restrict the optional probabilistic layer to normalized interpretations of at
  least five characters, keep shorter words on deterministic/user-rule paths,
  and enforce the identical post-augmentation limit in training and external
  unknown-typo evaluation. Record the applicability contract in signed model
  policy metadata.
- Preserve real three- and four-character bilingual Onboard collisions as a
  safety-only corpus, proving valid-source pre-model guards for every trigger
  without letting those ambiguous short tokens train the classifier.
- Select the retained epoch only on a development high-precision operating
  curve, prioritizing the full precision/recall/specificity/family-wise
  Wilson-FPR policy
  and using mean log loss only as the final tie-breaker; keep threshold data
  independent from optimization.
- Allocate the immutable 40-bucket namespace as 65/10/10/7.5/7.5 percent for
  train/development/calibration/threshold/test. A rejected 70% training
  experiment both regressed development recall and exceeded the exact-membership
  payload budget, so it is not part of the release design.
- Exclude every pre-seal candidate-quarantine signature from the separately
  built sealed test and validate candidate/test quarantine ownership in its
  original phase. Retain the consumed v2, v3 and v4 seals as rejected-run audit
  evidence. The v3 candidate passed pre-seal and the ordinary sealed slice, but
  its non-pause typo slice produced 10 false positives in 17,392 negatives
  (95% Wilson upper FPR 0.001058171), so no model was published. Rotate the
  strengthened protocol to the v4 namespace instead of reusing that test. The
  v4 candidate then passed selection with 9/23,067 ordinary and 8/17,220 typo
  false positives, but the independent sealed slice produced 14/23,090 and
  13/17,223 respectively (ordinary 95% Wilson upper FPR 0.001017564 and
  0.001291083), so it was also rejected without publication. The v5 candidate
  passed internal sealed gates, but the serving ensemble suppressed too much
  model recall and the first external protocol incorrectly treated flagged
  Hunspell stems as necessarily source-known. Keep the inspected v5 external
  corpus as development-only evidence, fix the runtime policy and methodology,
  and rotate both the internal split/seal and unseen external holdout to v6.
  Candidate v6 passed the ordinary and Pause sealed slices, but its non-pause
  typo slice produced 9 false positives among 15,812 negatives (upper 95%
  Wilson FPR 0.001081498 versus the 0.001 limit), so it was rejected without
  publication. Preserve `rejection-v6.json`, rotate to v7, and never reuse the
  revealed v6 test.
- Make pre-sealed threshold selection non-vacuous and complete: overall and
  typo precision floors of 0.9995, recall floors of 0.95/0.90, specificity
  0.999, and a 0.001 maximum family-wise 95% Wilson FPR upper bound for both.
  Correct the 12 primary selection comparisons (six triggers times overall and
  typo slices) with Bonferroni: per-comparison confidence
  0.9958333333333333 and pinned z-score 2.8652602385321333. Signed gate evidence
  records the correction, comparison count, confidence, z-score and endpoint;
  the independent sealed test keeps the ordinary 95% Wilson endpoint. Keep the
  independent sealed precision floor at 0.999 to provide explicit transfer
  headroom without weakening the closed gate.
  Training config schema 11 additionally enforces a maximum-one false-positive
  budget on every trigger's overall and typo selection slices before the
  sealed test can be materialized; this is at most 0.0045% of 22,552 negatives
  and remains subject to the strengthened family-wise Wilson bound.
  Require 0.96/0.91 overall/typo selection recall and 0.91/0.86 for Pause,
  preserving a one-percentage-point transfer reserve above the sealed floors.
  Require pause recall/typo recall of 0.90/0.85, the same Wilson bound and a 0.5
  logit margin over the strictest non-pause threshold; stop before sealed-test
  evaluation if selection is infeasible. Gate the guarded production detector
  on safety cases while retaining direct model and membership results only as
  raw diagnostics.
- Extend the pre-sealed gate to safety and selection-veto evidence, reject
  global lexicon truncation, and serialize/reload a trial KSLM before claiming
  the test namespace so numeric, quantization and payload-limit failures cannot
  consume the seal.
- Exercise the real production detector under neutral context and six reachable
  context extrema across sealed, typo, external unknown-typo, safety and
  source-known slices. Require no more total false positives than fallback or
  neutral, absolute precision/specificity/Wilson-FPR bounds, guarded-row
  reachability, and the fixed asymmetric recall policy. Use an exact-zero
  invariant for the finite safety/source-known adversarial sets instead of an
  underpowered Wilson interval.
- Store and compare the exact calibrated-logit threshold at runtime; expose its
  sigmoid-derived confidence only as diagnostics, avoiding saturated-probability
  comparisons. Certify exact classifier context invariance with fixed,
  label-independent context-stress profiles and the same per-trigger quality
  gates on threshold and sealed-test splits.
- Freeze external evaluation schema 2 to exact Hunspell dictionary/affix sizes
  and SHA-256 digests, expected lexical, unknown-typo-development and unseen
  unknown-typo-holdout corpus digests, at least 5,000 words per language, and
  the canonical list of all six runtime triggers. Build the v7 holdout without
  loading a model, under separate rank/choice namespaces, and prove zero
  overlap with 288,862 sealed and 10,000 development physical signatures.
- Avoid resorting and revalidating nearly one million already-validated uint64
  fingerprints inside the immutable KSLM constructor; cold loading of the
  current 10.4 MB artifact drops from roughly 0.7-1.0 s to 0.27-0.33 s while
  retaining payload ordering, uniqueness, checksum and corruption checks.
- Keep training config schema 11, KSLM schema 4 and external publication
  manifest schema 1 explicitly independent.
- Bind build provenance to the complete toolchain and protected-token hashes,
  candidate/full datasets, both quarantines, excluded test signatures,
  train-only scorer and Python/platform identity. Publish
  report, artifact and the final manifest commit marker as a rollback-capable
  bundle, and document a two-run byte-identical retraining procedure.
- Build candidate and sealed-test datasets in separate phases, bind the seal to
  the exact KSLM payload/runtime parameters, publish the registry atomically
  without replacement, and stop the evaluator before test construction or
  metric disclosure when provenance is invalid.

## 0.5.0 — 2026-08-28

- Add stable GitHub Release checks at startup and every six hours on Windows
  and Ubuntu, with a complete updates settings/status page on both platforms.
- On Windows, download the exact versioned Setup EXE, require its GitHub asset
  size and SHA-256 digest to match, install silently, and relaunch KeySwitch.
- Keep Ubuntu package replacement under APT authorization: notify about a new
  release and open its verified repository page instead of silently invoking
  elevated package installation.
- Cover update metadata validation, redirect restrictions, corrupted and
  interrupted downloads, state transitions and installer arguments with the
  mandatory 100% line/branch test gate.

## 0.4.0 — 2026-08-28

- Correct a likely wrong-layout word after 1.5 seconds without input, before a
  separator is typed, with a dedicated option to disable idle correction.
- Render Windows country flags at the maximum notification-area icon size
  without the former purple frame.
- Add an EveryLang-style learning prompt after a `Pause/Break` manual
  conversion. `Enter` immediately confirms the word as a switching rule,
  while Escape, unrelated input or an eight-second timeout dismisses it.
- Position the prompt at the text caret when the platform exposes it, with a
  pointer fallback on X11, and restore the original Windows target after the
  focused prompt closes.
- Install the AT-SPI bus runtime on Linux and fall back safely when the desktop
  accessibility service is disabled or unavailable.
- Keep repeated manual conversions as a configurable fallback and retain the
  strict 100% line/branch coverage gate for the expanded core and GTK UI.

## 0.3.0 — 2026-08-27

- Add a native Windows x64 backend using `WH_KEYBOARD_LL`, `ToUnicodeEx`,
  `WM_INPUTLANGCHANGEREQUEST` and `SendInput` without clipboard replacement.
- Preserve manual EN/RU layout choices and the same correction, manual-convert,
  undo, learning, context and exclusion semantics on both supported platforms.
- Add a Windows settings application with nine sections, live diagnostics,
  history, a real test field and complete controls for the shared settings.
- Add `.exe` file picking, active-window targeting and registered App Paths for
  application exclusions on Windows.
- Add per-user Windows logon autostart and a dynamic notification-area icon in
  either `EN/RU` or country-flag style; either mouse button opens the full menu.
- Prevent duplicate Windows instances and focus the existing KeySwitch window
  when the executable is launched again.
- Compile a source-free Windows standalone distribution with pinned Nuitka and
  publish both an Inno Setup installer and a portable ZIP.
- Pin native builds to stable Nuitka 4.2, which officially supports the Python
  3.14 runtime shipped by the current Ubuntu release.
- Bundle licensed Onboard EN/RU language models and all applicable runtime
  license texts in the Windows distribution.
- Add a real bidirectional Windows hook/`SendInput`/Tk correction E2E and make
  tag releases wait for both Debian and Windows artifacts before publishing
  unified checksums.
- Make silent installer tests verify that uninstall removes the application
  files and its per-user autostart registry value.
- Keep the platform-neutral Python contracts under the enhanced strict mypy
  profile and retain the 100% line/branch unit coverage gate.

## 0.2.1 — 2026-08-27

- Respect a manual XKB layout change by leaving the next completed word
  unchanged, with an opt-out switch in the autocorrection settings.

## 0.2.0 — 2026-08-27

- Enable XDG Autostart by default and keep its desktop entry synchronized.
- Add active-window capture, installed-application search and removable rows
  for application exclusions.
- Add a live tray layout indicator with selectable `EN/RU` and country-flag
  styles.
- Add a native left-click DBusMenu with settings, correction toggles, history,
  exclusions, about and quit actions.
- Replace exact-word-only detection with a precision-first ensemble of
  frequency lexicons, Hunspell morphology and smoothed character n-grams.
- Add per-application short-term language context, technical-token guards and
  conservative handling of ambiguous words.
- Learn explicit rules after repeated manual conversions and remember an
  automatic correction rejected with Undo; ordinary typed text is not stored.
- Correct words whose physical letter keys are punctuation in the other
  layout, including `,fpf` to `база`, while preserving punctuation boundaries.
- Add a reproducible 40,000-word detector benchmark with strict CI quality
  gates.
- Enforce an enhanced `mypy --strict` profile across application code, tests
  and developer tools, including typed GTK, D-Bus and ctypes boundaries.
- Compile the application with pinned Nuitka into an architecture-specific
  ELF Debian package without application Python source or bytecode files.
- Add package-structure, dynamic-link and packaged-native X11/DBusMenu E2E
  gates to both test and release workflows.

## 0.1.0 — 2026-08-26

- First public release for Ubuntu X11.
- Automatic bidirectional correction between English and Russian layouts.
- Manual conversion, correction undo and global pause hotkeys.
- GTK 4 and Libadwaita settings window with eight configuration pages.
- Application and word exclusions, local correction history and diagnostics.
- XDG autostart and StatusNotifierItem desktop integration.
- Reproducible `.deb` package build and tag-driven GitHub Release workflow.

#!/usr/bin/env bash
# Creates the code-signing certificate of KeySwitch UA for macOS, once, and prints how to give it to GitHub Actions.
#
# Why: macOS keeps the Accessibility permission for the designated requirement of the program. A build signed with the
# same certificate every time has the same requirement, so an update keeps the permission. The certificate is
# self-signed: it costs nothing and needs no Apple account; Gatekeeper still asks once, at the first start, to confirm.
#
# The certificate must stay the same for ever: keep the .p12 file and its password safe (a password manager), and never
# commit them. A new certificate means one more request for the permission on every Mac.
#
# Usage: packaging/macos-signing-certificate.sh [output-directory]   (default: ~/KeySwitchUA-signing)
# Then, with the GitHub CLI, from the repository:
#   gh secret set MACOS_CERTIFICATE_P12 -R OWNER/REPO < ~/KeySwitchUA-signing/KeySwitchUA-signing.p12.base64
#   gh secret set MACOS_CERTIFICATE_PASSWORD -R OWNER/REPO < ~/KeySwitchUA-signing/password.txt
set -euo pipefail

name="KeySwitch UA Signing"
output_dir="${1:-$HOME/KeySwitchUA-signing}"
mkdir -p "$output_dir"
chmod 700 "$output_dir"
key="$output_dir/KeySwitchUA-signing.key"
certificate="$output_dir/KeySwitchUA-signing.crt"
bundle="$output_dir/KeySwitchUA-signing.p12"
password_file="$output_dir/password.txt"

if [[ -e "$bundle" ]]; then
    printf '%s already exists: keep using it. Delete it first to make a new certificate.\n' "$bundle" >&2
    exit 1
fi

config="$(mktemp)"
trap 'rm -f "$config"' EXIT
cat > "$config" <<CONF
[req]
distinguished_name = dn
x509_extensions = ext
prompt = no
[dn]
CN = $name
[ext]
basicConstraints = critical, CA:false
keyUsage = critical, digitalSignature
extendedKeyUsage = critical, codeSigning
subjectKeyIdentifier = hash
CONF

openssl req -x509 -newkey rsa:2048 -nodes -days 7300 -keyout "$key" -out "$certificate" -config "$config"
openssl rand -base64 24 | tr -d '\n' > "$password_file"
# 3DES and SHA-1 for the bag: the only algorithms `security import` reads, with OpenSSL 3 and LibreSSL alike.
openssl pkcs12 -export -inkey "$key" -in "$certificate" -name "$name" \
    -keypbe PBE-SHA1-3DES -certpbe PBE-SHA1-3DES -macalg sha1 \
    -passout "file:$password_file" -out "$bundle"
base64 < "$bundle" | tr -d '\n' > "$bundle.base64"
rm -f "$key"
chmod 600 "$bundle" "$bundle.base64" "$password_file"

# The repository the secrets belong to: the one of `origin`. With a second remote (upstream), gh asks for it.
repository="$(git -C "$(dirname "${BASH_SOURCE[0]}")" remote get-url origin 2>/dev/null \
    | sed -nE 's#^(https://github\.com/|git@github\.com:)([^/]+/[^/]+)$#\2#p' | sed 's/\.git$//')"
repository="${repository:-OWNER/REPO}"

cat <<DONE

Certificate "$name" created in $output_dir
  KeySwitchUA-signing.p12          the certificate with its private key (keep it, do not commit it)
  KeySwitchUA-signing.p12.base64   the same, for the GitHub secret
  password.txt                     its password

Add both secrets to the repository (Settings > Secrets and variables > Actions), or with the GitHub CLI:
  gh secret set MACOS_CERTIFICATE_P12 -R $repository < "$bundle.base64"
  gh secret set MACOS_CERTIFICATE_PASSWORD -R $repository < "$password_file"

The next build on main is signed with it. To sign local builds too, import it into the login keychain
(double-click the .p12), trust it for code signing in Keychain Access, and run:
  KEYSWITCH_SIGN_IDENTITY="$name" packaging/build-rust-macos.sh
DONE

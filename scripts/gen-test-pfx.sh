#!/usr/bin/env bash
# Issues FIR-style test .pfx files from the test CA (testdata/test/pki/root-ca). NO legal value: only for
# development systems that trust root-ca.pem (APP__SIGNING__TRUST_ANCHORS in the API, the agent's trust_anchors).
#
# Input: one "DNI|APELLIDOS|NOMBRES" per line on stdin.
#   echo "70000001|QUISPE HUAMAN|MARIA ELENA" | scripts/gen-test-pfx.sh [out_dir] [password]
# Output: <out_dir>/<DNI>.pfx (default target/test-pfx, password prueba123), chain included.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
PKI="$ROOT/testdata/test/pki"
OUT="${1:-$ROOT/target/test-pfx}"
PASS="${2:-prueba123}"
DAYS="${DAYS:-730}"

mkdir -p "$OUT"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

cat > "$WORK/ext.cnf" <<'EOF'
basicConstraints = critical, CA:FALSE
keyUsage = critical, digitalSignature, nonRepudiation
extendedKeyUsage = emailProtection, clientAuth
subjectKeyIdentifier = hash
authorityKeyIdentifier = keyid
EOF

count=0
while IFS='|' read -r dni apellidos nombres; do
    dni="$(echo "$dni" | tr -d '[:space:]')"
    [ -z "$dni" ] && continue
    cn="$apellidos $nombres FIR $dni soft"
    openssl req -new -newkey rsa:2048 -nodes -keyout "$WORK/$dni.key" -out "$WORK/$dni.csr" \
        -subj "/C=PE/serialNumber=PNOPE-$dni/SN=$apellidos/GN=$nombres/CN=$cn" 2>/dev/null
    openssl x509 -req -in "$WORK/$dni.csr" -CA "$PKI/root-ca.pem" -CAkey "$PKI/root-ca.key.pem" \
        -set_serial "0x$(openssl rand -hex 16)" -days "$DAYS" -sha256 \
        -extfile "$WORK/ext.cnf" -out "$WORK/$dni.pem" 2>/dev/null
    openssl pkcs12 -export -inkey "$WORK/$dni.key" -in "$WORK/$dni.pem" -certfile "$PKI/root-ca.pem" \
        -name "$cn" -passout "pass:$PASS" -out "$OUT/$dni.pfx"
    echo "$OUT/$dni.pfx  $cn"
    count=$((count + 1))
done

echo "$count certificado(s) en $OUT (contraseña: $PASS). Raíz a confiar: $PKI/root-ca.pem"

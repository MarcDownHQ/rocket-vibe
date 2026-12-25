#!/usr/bin/env bash
# Starts a built Vibez image with a throwaway Firebase key and waits until it is ready.
# Usage: check-image.sh <image>
set -euo pipefail

image=${1:?usage: check-image.sh <image>}
name="vibez-image-check-$$"
work=$(mktemp -d)

# shellcheck disable=SC2329
cleanup() {
  docker rm -f "$name-server" "$name-postgres" >/dev/null 2>&1 || true
  docker volume rm "$name" >/dev/null 2>&1 || true
  docker network rm "$name" >/dev/null 2>&1 || true
  rm -rf "$work"
}
trap cleanup EXIT

openssl genpkey -algorithm RSA -pkeyopt rsa_keygen_bits:2048 -out "$work/key.pem" 2>/dev/null
KEY="$work/key.pem" node -e '
  const key = require("node:fs").readFileSync(process.env.KEY, "utf8");
  console.log(JSON.stringify({
    type: "service_account",
    project_id: "image-check",
    private_key_id: "image-check",
    private_key: key,
    client_email: "image-check@image-check.iam.gserviceaccount.com",
    client_id: "0",
    auth_uri: "https://accounts.google.com/o/oauth2/auth",
    token_uri: "https://oauth2.googleapis.com/token",
  }));' >"$work/fcm.json"

docker network create "$name" >/dev/null
docker volume create "$name" >/dev/null
docker run --rm -i --user 0 --entrypoint sh -v "$name:/config" "$image" \
  -c 'umask 077; cat >/config/fcm.json; chown -R 10001 /config' <"$work/fcm.json"
docker run -d --name "$name-postgres" --network "$name" --network-alias postgres \
  -e POSTGRES_USER=vibez -e POSTGRES_DB=vibez -e POSTGRES_HOST_AUTH_METHOD=trust \
  postgres:18-alpine >/dev/null
for _ in $(seq 60); do
  docker exec "$name-postgres" pg_isready -q -h 127.0.0.1 -U vibez -d vibez && break
  sleep 1
done
docker run -d --name "$name-server" --network "$name" --network-alias server \
  -e DATABASE_URL=postgres://vibez@postgres/vibez -e VIBEZ_BIND=0.0.0.0:3400 \
  -e VIBEZ_FCM_CONFIG_FILE=/config/fcm.json -v "$name:/config:ro" "$image" >/dev/null

for _ in $(seq 60); do
  if docker exec "$name-postgres" wget -q -O /dev/null http://server:3400/health/ready 2>/dev/null; then
    echo "$image starts with a Firebase key"
    exit 0
  fi
  [ "$(docker inspect -f '{{.State.Running}}' "$name-server")" = true ] || break
  sleep 1
done
echo "$image does not start with a Firebase key" >&2
docker logs "$name-server" >&2
exit 1

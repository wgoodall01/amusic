#!/usr/bin/env bash
# Tests a built image: that it serves the app, and that it stops when it should.
# Usage: scripts/test_container.sh IMAGE
set -euo pipefail

image=$1
cd "$(dirname "$0")/.."
folders=$(mktemp -d)
mkdir "$folders/app" "$folders/media"
containers=()
trap 'docker rm -f "${containers[@]}" >/dev/null 2>&1; rm -rf "$folders"' EXIT

fail() {
	echo "FAILED: $1"
	docker logs "$id" 2>&1 | tail -20
	exit 1
}

# Starts a container, as $id. Read-only, to be sure that it only writes to /data/app.
start() {
	id=$(docker run -d --read-only --cap-drop ALL --user "$(id -u):$(id -g)" -p 127.0.0.1::8080 "$@" "$image")
	containers+=("$id")
}
mounts=(-v "$folders/app:/data/app" -v "$folders/media:/data/media:ro")

# Waits for a line from docker inspect to become what it should be
expect() {
	for _ in $(seq 100); do
		actual=$(docker inspect -f "$1" "$id")
		[ "$actual" = "$2" ] && return
		sleep 0.2
	done
	fail "expected $1 to be $2, not $actual"
}

# From outside, so that it can answer after the container has stopped
kill_process() {
	docker run --rm --pid "container:$id" --user "$(id -u)" busybox pkill -KILL -x "$1"
}

echo "== It serves the app"
start "${mounts[@]}"
expect '{{.State.Health.Status}}' healthy
url="http://$(docker port "$id" 8080)"
(cd pkg/web && BASE_URL=$url bun run e2e)

echo "== It has the ffmpeg that it needs"
encoders=$(docker exec "$id" ffmpeg -hide_banner -encoders)
for encoder in flac libopus; do
	grep -q " $encoder " <<<"$encoders" || fail "ffmpeg can't write $encoder"
done
docker exec "$id" ffprobe -version >/dev/null || fail "there's no ffprobe"

echo "== It caches only what never changes"
headers() { curl -sS -o /dev/null -D - "$url$1" | tr -d '\r'; }
asset=$(curl -sS "$url/" | grep -oE '/assets/[^"]+\.js' | head -1)
grep -qi '^cache-control:.*immutable' <<<"$(headers "$asset")" || fail "$asset isn't cached"
grep -qi '^cache-control: no-cache' <<<"$(headers /)" || fail "the page is cached"
grep -q 404 <<<"$(headers /assets/none.js | head -1)" || fail "a missing asset isn't a 404"
grep -qi immutable <<<"$(headers /assets/none.js)" && fail "a missing asset is cached"

echo "== docker stop is quick and clean"
SECONDS=0
docker stop "$id" >/dev/null
[ $SECONDS -lt 5 ] || fail "stopping took $SECONDS seconds"
expect '{{.State.ExitCode}}' 0

for process in server caddy; do
	echo "== If $process dies, the container fails"
	start "${mounts[@]}"
	expect '{{.State.Health.Status}}' healthy
	kill_process $process
	expect '{{.State.Status}} {{.State.ExitCode}}' 'exited 1'
done

echo "== Docker can restart it"
start "${mounts[@]}" --restart unless-stopped
expect '{{.State.Health.Status}}' healthy
kill_process server
expect '{{.RestartCount}} {{.State.Health.Status}}' '1 healthy'

echo "== The users are still there"
url="http://$(docker port "$id" 8080)"
grep -q '"needs_first_time_setup":false' <<<"$(curl -sS "$url/api/auth/metadata")" || fail "it asks for a first user again"

echo "== It doesn't start without a folder for the library"
start -v "$folders/media:/data/media:ro"
expect '{{.State.Status}} {{.State.ExitCode}}' 'exited 1'
grep -q 'Failed to open /data/app/amusic.db' <<<"$(docker logs "$id" 2>&1)" || fail "the log doesn't say why"

echo "== It's unhealthy without the music"
start -v "$folders/app:/data/app" --health-interval 1s --health-start-period 0s
expect '{{.State.Health.Status}}' unhealthy
url="http://$(docker port "$id" 8080)"
grep -q '"media_root":"unhealthy"' <<<"$(curl -sS "$url/api/v1/health")" || fail "health doesn't say why"

echo "All passed"

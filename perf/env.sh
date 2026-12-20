# Shared settings for the perf scripts. Override any of these in the environment.
REPO="${REPO:-$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)}"
WORK="${WORK:-${TMPDIR:-/tmp}/recon-perf}"
# Only build_template.sh needs these four: the dataset directory, a checkout of the
# configurator, and the merchant and profile whose configuration it applies.
DATA="${DATA:-}"
CONFIGURATOR="${CONFIGURATOR:-}"
MERCHANT="${MERCHANT:-}"
PROFILE="${PROFILE:-}"
BIN="${BIN:-$WORK/bin/recon}"
PORT=8080
BASE="http://localhost:$PORT"
export PGPASSWORD=postgres
psql_db() { psql -h localhost -U postgres -d "$1" -At -F '|' -c "$2"; }
secret_from_test_toml() { grep -E "^$1" "$REPO/config/test.toml" | sed -E 's/.*= *"(.*)"/\1/'; }
ADMIN_KEY="$(secret_from_test_toml admin_api_key)"
JWT_SECRET="$(secret_from_test_toml jwt_secret)"
mkdir -p "$WORK"

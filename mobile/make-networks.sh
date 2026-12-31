#!/bin/bash
# Build the small networks that the sample app and the Swift tests open, from
# the São Paulo sample of the repository (r/inst/extdata/spo):
#
#   ios-example/PeabiruExample/sao-paulo.network   the streets, for cars alone
#   swift/Tests/Networks/sao-paulo.network         the same
#   swift/Tests/Networks/with-transit.network      with the stops of the feed,
#       the network of the tables that all packages are tested with
#       (js/tests/data)
#   swift/Tests/Networks/no-hierarchy.network      without the car hierarchy
set -euo pipefail
cd "$(dirname "$0")"
sample=../r/inst/extdata/spo
tests=swift/Tests/Networks
app=ios-example/PeabiruExample
mkdir -p "$tests"
save() {
  cargo run --quiet --release --locked --manifest-path ../Cargo.toml -p peabiru-cli -- \
    build "$1" --street-names --mappable --save-network "$2" "${@:3}"
}
save $sample/spo_osm.pbf "$app/sao-paulo.network" --car-hierarchy --car-only
cp "$app/sao-paulo.network" "$tests/"
save $sample "$tests/with-transit.network" --car-hierarchy
save $sample/spo_osm.pbf "$tests/no-hierarchy.network" --car-only
ls -l "$app/sao-paulo.network" "$tests"

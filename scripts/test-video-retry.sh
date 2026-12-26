#!/bin/bash
# Standalone Apple picture tests. Run on a Mac with Swift, without an app, network or media.
set -euo pipefail
cd "$(dirname "$0")/.."
for platform in ios macos; do
    {
        echo 'import Foundation'
        sed -n '/^private enum PictureRetry {/,/^}/p; /^private func pictureRate(/,/^}/p' \
            "apps/$platform/Needle/VideoEngine.swift"
        cat <<'SWIFT'
func delay(_ status: Int, _ value: String?) -> Double? {
    PictureRetry.seconds(status: status, value: value, date: "Sun, 06 Nov 1994 08:49:37 GMT")
}
precondition(delay(429, nil) == 300)
precondition(delay(429, "-1") == 300)
precondition(delay(429, " 0 ") == 1)
precondition(delay(503, " 7200 ") == 7200)
precondition(delay(503, "999999999999999999999") == 86400)
precondition(delay(503, "Sun, 06 Nov 1994 08:49:47 GMT") == 10)
precondition(delay(503, "Sun, 06 Nov 1994 08:49:36 GMT") == nil)
precondition(delay(503, "n/a") == nil)
precondition(delay(403, "90") == nil)
precondition(pictureRate(1, drift: -8) == 1)
precondition(pictureRate(1.75, drift: -0.31) == 1.75)
precondition(pictureRate(1, drift: -0.1) == 1.04)
precondition(pictureRate(4, drift: -0.1) == 4)
precondition(pictureRate(0.25, drift: 0.1) == 0.25)

let url = URL(string: "https://media.invalid/video?first")!
let key = PictureRetry.origin(url)
precondition(key == PictureRetry.origin(URL(string: "https://MEDIA.invalid:443/new?second")))
func record(_ seconds: String) {
    let response = HTTPURLResponse(url: url, statusCode: 503, httpVersion: nil,
                                   headerFields: ["retry-after": seconds])!
    precondition(PictureRetry.record(response, requested: url))
}
record("1")
precondition(PictureRetry.enter(key).delay > 0)
precondition(PictureRetry.remaining(PictureRetry.origin(URL(string: "https://media.invalid:8443"))) == 0)
Thread.sleep(forTimeInterval: 1.05)
func probe() {
    let result = PictureRetry.enter(key)
    precondition(result.delay == 0 && result.probe != nil)
    withExtendedLifetime(result.probe) {
        precondition(PictureRetry.enter(key).delay > 0)
        record("7200")
        record("2")
    }
}
probe()
precondition(PictureRetry.remaining(key) > 7100)
SWIFT
    } | swift -
    echo "$platform video retry tests passed"
done

import Foundation

/// The library id the core gives a source's song (`sources::track_id`): "src-" and the first 32
/// hex digits of the BLAKE3 hash of its path, `source://<source id>/<the service's id>` (with
/// `%`, `/`, `#`, `\` and `?` written as `%XX`). With it a source's song that is not in the
/// library is the same song as the one the core plays: its row lights while it plays.
enum SourceIDs {
    static let scheme = "source://"

    /// The path the core keeps for a source's song.
    static func path(source: String, id: String) -> String {
        var encoded = ""
        for c in id {
            if "%/#\\?".contains(c), let ascii = c.asciiValue {
                encoded += String(format: "%%%02X", ascii)
            } else {
                encoded.append(c)
            }
        }
        return scheme + source + "/" + encoded
    }

    /// The core's library id of a source's song; nil for a path too long to hash here (over
    /// 1,024 bytes: never seen; the caller has its own id then).
    static func trackID(source: String, id: String) -> String? {
        guard let digest = Blake3.hash(Array(path(source: source, id: id).utf8)) else { return nil }
        return "src-" + digest.prefix(16).map { String(format: "%02x", $0) }.joined()
    }
}

/// BLAKE3 (the hash the core uses for ids), for one chunk: inputs of at most 1,024 bytes, a
/// 32-byte hash. Only what the ids need.
enum Blake3 {
    private static let iv: [UInt32] = [0x6A09_E667, 0xBB67_AE85, 0x3C6E_F372, 0xA54F_F53A,
                                       0x510E_527F, 0x9B05_688C, 0x1F83_D9AB, 0x5BE0_CD19]
    private static let permutation = [2, 6, 3, 10, 7, 0, 4, 13, 1, 11, 12, 5, 9, 14, 15, 8]
    private static let chunkStart: UInt32 = 1, chunkEnd: UInt32 = 2, root: UInt32 = 8

    static func hash(_ input: [UInt8]) -> [UInt8]? {
        guard input.count <= 1024 else { return nil }
        var cv = iv
        let blocks = max(1, (input.count + 63) / 64)
        for b in 0..<blocks {
            let start = b * 64
            let end = min(input.count, start + 64)
            var block = [UInt8](repeating: 0, count: 64)
            if start < end { block.replaceSubrange(0..<(end - start), with: input[start..<end]) }
            var words = [UInt32](repeating: 0, count: 16)
            for i in 0..<16 {
                words[i] = UInt32(block[i * 4]) | UInt32(block[i * 4 + 1]) << 8 | UInt32(block[i * 4 + 2]) << 16 | UInt32(block[i * 4 + 3]) << 24
            }
            var flags: UInt32 = 0
            if b == 0 { flags |= chunkStart }
            if b == blocks - 1 { flags |= chunkEnd | root }
            cv = Array(compress(cv, words, length: UInt32(end - start), flags: flags).prefix(8))
        }
        var out: [UInt8] = []
        for word in cv { for k in 0..<4 { out.append(UInt8((word >> (8 * UInt32(k))) & 0xFF)) } }
        return out
    }

    private static func compress(_ cv: [UInt32], _ block: [UInt32], length: UInt32, flags: UInt32) -> [UInt32] {
        var s = cv + Array(iv.prefix(4)) + [0, 0, length, flags]
        var m = block
        func g(_ a: Int, _ b: Int, _ c: Int, _ d: Int, _ x: UInt32, _ y: UInt32) {
            s[a] = s[a] &+ s[b] &+ x
            s[d] = rotate(s[d] ^ s[a], 16)
            s[c] = s[c] &+ s[d]
            s[b] = rotate(s[b] ^ s[c], 12)
            s[a] = s[a] &+ s[b] &+ y
            s[d] = rotate(s[d] ^ s[a], 8)
            s[c] = s[c] &+ s[d]
            s[b] = rotate(s[b] ^ s[c], 7)
        }
        for round in 0..<7 {
            g(0, 4, 8, 12, m[0], m[1])
            g(1, 5, 9, 13, m[2], m[3])
            g(2, 6, 10, 14, m[4], m[5])
            g(3, 7, 11, 15, m[6], m[7])
            g(0, 5, 10, 15, m[8], m[9])
            g(1, 6, 11, 12, m[10], m[11])
            g(2, 7, 8, 13, m[12], m[13])
            g(3, 4, 9, 14, m[14], m[15])
            if round < 6 { m = permutation.map { m[$0] } }
        }
        for i in 0..<8 {
            s[i] ^= s[i + 8]
            s[i + 8] ^= cv[i]
        }
        return s
    }

    private static func rotate(_ x: UInt32, _ n: UInt32) -> UInt32 { (x >> n) | (x << (32 - n)) }
}

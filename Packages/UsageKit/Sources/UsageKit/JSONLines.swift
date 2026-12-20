import Foundation

/// 조각 사이에 걸친 줄만 보관한다. 너무 긴 줄은 다음 줄바꿈까지 건너뛴다.
struct JSONLines {
    let limit: Int
    private var pending = Data()
    private var skipping = false

    init(limit: Int = 8 * 1024 * 1024) { self.limit = limit }

    mutating func append(_ chunk: Data, onLine: (Data) -> Void) {
        var start = chunk.startIndex
        while start < chunk.endIndex {
            let end = chunk[start...].firstIndex(of: 10) ?? chunk.endIndex
            if !skipping && end - start <= limit - pending.count {
                pending.append(contentsOf: chunk[start..<end])
            } else {
                pending.removeAll()
                skipping = true
            }
            guard end != chunk.endIndex else { break }
            if !skipping && !pending.isEmpty { onLine(pending) }
            pending.removeAll(keepingCapacity: true)
            skipping = false
            start = chunk.index(after: end)
        }
    }

    mutating func finish(onLine: (Data) -> Void) {
        if !skipping && !pending.isEmpty { onLine(pending) }
        pending.removeAll()
        skipping = false
    }
}

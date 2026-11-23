import Foundation
import Network

/// The network as the system sees it (the store's one `NWPathMonitor`), told to whoever waits
/// on it (DESIGN part 18): the picture reader tries again at once when the path is back or has
/// changed (Wi-Fi -> mobile data and back). Fed on the monitor's queue; listeners are called
/// there and hop to their own queue.
final class NetworkWatch: @unchecked Sendable {
    static let shared = NetworkWatch()

    enum Change: Sendable, Equatable {
        /// There was no network; now there is.
        case back
        /// Another way out (Wi-Fi -> mobile data, or back): old connections and links may be dead.
        case changed
        /// No network now.
        case gone
    }

    private let lock = NSLock()
    private var known = false
    private var up = true
    private var way: NWInterface.InterfaceType?
    private var listeners: [UUID: @Sendable (Change) -> Void] = [:]

    /// A new path from the monitor; returns what changed (nil: nothing that matters, or the
    /// first path at the start).
    @discardableResult
    func seen(_ path: NWPath) -> Change? {
        let nowUp = path.status == .satisfied
        // The way the system sends by now: the first of the interfaces it may use.
        let nowWay = nowUp ? path.availableInterfaces.first?.type : nil
        let change: Change? = lock.withLock {
            defer { known = true; up = nowUp; way = nowWay }
            guard known else { return nil }
            if !nowUp { return up ? .gone : nil }
            if !up { return .back }
            return nowWay != way ? .changed : nil
        }
        guard let change else { return nil }
        VideoLog.note("network \(change)")
        let all = lock.withLock { Array(listeners.values) }
        for listener in all { listener(change) }
        return change
    }

    func listen(_ listener: @escaping @Sendable (Change) -> Void) -> UUID {
        let id = UUID()
        lock.withLock { listeners[id] = listener }
        return id
    }

    func stop(_ id: UUID) {
        _ = lock.withLock { listeners.removeValue(forKey: id) }
    }
}

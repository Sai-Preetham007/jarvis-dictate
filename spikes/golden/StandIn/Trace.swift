// Writes the golden trace: one JSON object per line, in call order.
// Set JARVIS_TRACE=<path> to choose the file.
import Foundation

/// A tiny JSON value with exact float rendering (Swift's shortest round-trip form).
enum J {
    case s(String), i(Int), d(Double), f(Float), b(Bool), null
    case arr([J]), obj([(String, J)])

    static func str(_ v: String?) -> J { v.map { .s($0) } ?? .null }
    static func floats(_ v: [Float]) -> J { .arr(v.map { .f($0) }) }

    func render(_ out: inout String) {
        switch self {
        case .s(let v): J.renderString(v, &out)
        case .i(let v): out += String(v)
        case .d(let v):
            precondition(v.isFinite, "non-finite double in trace")
            out += String(describing: v)
        case .f(let v):
            precondition(v.isFinite, "non-finite float in trace")
            out += String(describing: v)
        case .b(let v): out += v ? "true" : "false"
        case .null: out += "null"
        case .arr(let items):
            out += "["
            for (n, item) in items.enumerated() {
                if n > 0 { out += "," }
                item.render(&out)
            }
            out += "]"
        case .obj(let fields):
            out += "{"
            for (n, (key, value)) in fields.enumerated() {
                if n > 0 { out += "," }
                J.renderString(key, &out)
                out += ":"
                value.render(&out)
            }
            out += "}"
        }
    }

    static func renderString(_ s: String, _ out: inout String) {
        out += "\""
        for u in s.unicodeScalars {
            switch u {
            case "\"": out += "\\\""
            case "\\": out += "\\\\"
            case "\n": out += "\\n"
            case "\r": out += "\\r"
            case "\t": out += "\\t"
            default:
                if u.value < 0x20 {
                    out += String(format: "\\u%04x", u.value)
                } else {
                    out.unicodeScalars.append(u)
                }
            }
        }
        out += "\""
    }
}

public enum __JarvisTrace {
    nonisolated(unsafe) static var handle: FileHandle? = {
        guard let path = ProcessInfo.processInfo.environment["JARVIS_TRACE"] else { return nil }
        FileManager.default.createFile(atPath: path, contents: nil)
        return FileHandle(forWritingAtPath: path)
    }()
    nonisolated(unsafe) static var seq = 0
    nonisolated(unsafe) static var lastInstance = 0

    static func newInstance() -> Int {
        lastInstance += 1
        return lastInstance
    }

    static func emit(_ fields: [(String, J)]) {
        seq += 1
        var line = ""
        J.obj([("seq", .i(seq))] + fields).render(&line)
        line += "\n"
        handle?.write(Data(line.utf8))
    }

    /// One API call (or property read) with its real inputs and real result.
    /// `line` is the call site in the calling file, when the API can capture it.
    static func call(_ op: String, instance: Int? = nil, line: UInt? = nil, args: [(String, J)] = [], result: J) {
        emit([
            ("kind", .s("call")),
            ("op", .s(op)),
            ("instance", instance.map { .i($0) } ?? .null),
            ("line", line.map { .i(Int($0)) } ?? .null),
            ("args", .obj(args)),
            ("result", result),
        ])
    }

    public static func assertBegin(line: UInt) {
        emit([("kind", .s("assert_begin")), ("line", .i(Int(line)))])
    }

    public static func assertEnd(line: UInt, result: Bool) {
        emit([("kind", .s("assert_end")), ("line", .i(Int(line))), ("result", .b(result))])
    }
}

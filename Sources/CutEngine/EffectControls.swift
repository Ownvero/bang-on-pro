import Foundation

/// One keyframe of a property: `t` is the clip's own source time in seconds, so keys stay on the same picture
/// when the clip is trimmed or moved, as in Premiere. `ease` controls how the move leaving this keyframe
/// accelerates ("ease" / "ease_in" / "ease_out" / nil = linear).
public struct Keyframe: Codable, Equatable {
    public var t: Double
    public var v: Double
    public var ease: String?
    public init(t: Double, v: Double, ease: String? = nil) { self.t = t; self.v = v; self.ease = ease }
}

/// A property in Effect Controls: a fixed value, or keyframes (interpolated between them, held before the first and
/// after the last).
public struct MotionParam: Codable, Equatable {
    public var value: Double
    public var keys: [Keyframe]?
    public init(_ value: Double) { self.value = value }

    public var animated: Bool { !(keys ?? []).isEmpty }

    public static func curve(_ f: Double, ease: String?) -> Double {
        let u = max(0, min(1, f))
        switch ease?.lowercased() {
        case "ease", "ease_in_out", "smooth":
            return u < 0.5 ? 4 * u * u * u : 1 - pow(-2 * u + 2, 3) / 2
        case "ease_in", "in":
            return u * u * u
        case "ease_out", "out":
            return 1 - pow(1 - u, 3)
        default:
            return u
        }
    }

    public func at(_ t: Double) -> Double {
        guard let k = keys, !k.isEmpty else { return value }
        let s = k.sorted { $0.t < $1.t }
        if t <= s[0].t { return s[0].v }
        if t >= s[s.count - 1].t { return s[s.count - 1].v }
        for i in 1..<s.count where t <= s[i].t {
            let a = s[i - 1], b = s[i]
            let f = b.t - a.t > 1e-9 ? (t - a.t) / (b.t - a.t) : 1
            return a.v + (b.v - a.v) * Self.curve(f, ease: a.ease)
        }
        return s[s.count - 1].v
    }

    /// Sets an animated transition from `v0` at `t0` to `v1` at `t1` (preserving keyframes outside `[t0, t1]`).
    /// When `holdBefore` is true and the property had another value before `t0`, inserts a hold key just before `t0`
    /// so earlier frames stay untouched.
    public mutating func setRamp(from v0: Double, to v1: Double, t0: Double, t1: Double, ease: String? = "ease", holdBefore: Bool = false) {
        let beforeVal = at(t0)
        let e = (ease == nil || ease == "linear") ? nil : ease
        var k = (keys ?? []).filter { $0.t < t0 - 1.0 / 120 || $0.t > t1 + 1.0 / 120 }
        if holdBefore, abs(beforeVal - v0) > 1e-4 {
            k.append(Keyframe(t: t0 - 1.0 / 60, v: beforeVal))
        }
        k.append(Keyframe(t: t0, v: v0, ease: e))
        if t1 > t0 + 1.0 / 120 {
            k.append(Keyframe(t: t1, v: v1))
        }
        keys = k.sorted { $0.t < $1.t }
    }

    /// The value at time t: a keyframe there when the property is animated, else the fixed value.
    public mutating func set(_ v: Double, at t: Double) {
        guard var k = keys, !k.isEmpty else { value = v; return }
        if let i = k.firstIndex(where: { abs($0.t - t) < 1.0 / 120 }) { k[i].v = v } else { k.append(Keyframe(t: t, v: v)) }
        keys = k.sorted { $0.t < $1.t }
    }

    /// The stopwatch: on starts keyframing with a key at t holding the current value; off drops every key and
    /// keeps the value at t.
    public mutating func toggleAnimation(at t: Double) {
        if animated { value = at(t); keys = nil } else { keys = [Keyframe(t: t, v: value)] }
    }

    public func hasKey(at t: Double) -> Bool { (keys ?? []).contains { abs($0.t - t) < 1.0 / 120 } }

    /// Adds a key at t (holding the value there) or removes the one that is there.
    public mutating func toggleKey(at t: Double) {
        guard var k = keys else { return }
        if let i = k.firstIndex(where: { abs($0.t - t) < 1.0 / 120 }) {
            let v = k[i].v
            k.remove(at: i)
            if k.isEmpty { keys = nil; value = v } else { keys = k }
        } else { k.append(Keyframe(t: t, v: at(t))); keys = k.sorted { $0.t < $1.t } }
    }

    public func previousKey(before t: Double) -> Double? { (keys ?? []).map(\.t).filter { $0 < t - 1.0 / 120 }.max() }
    public func nextKey(after t: Double) -> Double? { (keys ?? []).map(\.t).filter { $0 > t + 1.0 / 120 }.min() }

    public func ease(at t: Double) -> String {
        guard let k = keys?.first(where: { abs($0.t - t) < 1.0 / 120 }) else { return "linear" }
        return k.ease ?? "linear"
    }

    public mutating func setEase(_ ease: String?, at t: Double) {
        guard var k = keys, let i = k.firstIndex(where: { abs($0.t - t) < 1.0 / 120 }) else { return }
        k[i].ease = (ease == nil || ease == "linear") ? nil : ease
        keys = k
    }

    public mutating func moveKey(from oldT: Double, to newT: Double) {
        guard var k = keys, let i = k.firstIndex(where: { abs($0.t - oldT) < 1.0 / 120 }) else { return }
        k[i].t = newT
        keys = k.sorted { $0.t < $1.t }
    }

    public mutating func removeKey(at t: Double) {
        guard var k = keys, let i = k.firstIndex(where: { abs($0.t - t) < 1.0 / 120 }) else { return }
        let v = k[i].v
        k.remove(at: i)
        if k.isEmpty { keys = nil; value = v } else { keys = k }
    }
}

/// Premiere's fixed effects on a clip: Motion (position, scale, rotation), Opacity, Crop and Flip.
public struct EffectControls: Codable, Equatable {
    /// Position, as an offset of the picture's centre from the frame's centre: fractions of the frame's width and
    /// height (down is positive). The panel shows them as pixels, like Premiere.
    public var x = MotionParam(0)
    public var y = MotionParam(0)
    /// Percent.
    public var scale = MotionParam(100)
    /// Degrees, clockwise.
    public var rotation = MotionParam(0)
    /// Percent.
    public var opacity = MotionParam(100)
    /// Crop percentages from each edge (0…100, nil = 0).
    public var cropTop: Double?
    public var cropBottom: Double?
    public var cropLeft: Double?
    public var cropRight: Double?
    /// Horizontal / vertical mirror flip (nil = false).
    public var flipH: Bool?
    public var flipV: Bool?
    public init() {}

    public var isIdentity: Bool {
        x == MotionParam(0) && y == MotionParam(0) && scale == MotionParam(100) && rotation == MotionParam(0) && opacity == MotionParam(100)
            && (cropTop ?? 0) < 1e-4 && (cropBottom ?? 0) < 1e-4 && (cropLeft ?? 0) < 1e-4 && (cropRight ?? 0) < 1e-4
            && flipH != true && flipV != true
    }

    public struct Sample: Equatable {
        public var x, y, scale, rotation, opacity: Double
        public var cropTop: Double = 0, cropBottom: Double = 0, cropLeft: Double = 0, cropRight: Double = 0
        public var flipH: Bool = false, flipV: Bool = false
    }
    public func at(_ t: Double) -> Sample {
        Sample(x: x.at(t), y: y.at(t), scale: scale.at(t), rotation: rotation.at(t), opacity: opacity.at(t),
               cropTop: max(0, min(99, cropTop ?? 0)), cropBottom: max(0, min(99, cropBottom ?? 0)),
               cropLeft: max(0, min(99, cropLeft ?? 0)), cropRight: max(0, min(99, cropRight ?? 0)),
               flipH: flipH == true, flipV: flipV == true)
    }

    public enum Property: String, CaseIterable { case x, y, scale, rotation, opacity }
    public subscript(p: Property) -> MotionParam {
        get { switch p { case .x: x; case .y: y; case .scale: scale; case .rotation: rotation; case .opacity: opacity } }
        set { switch p { case .x: x = newValue; case .y: y = newValue; case .scale: scale = newValue; case .rotation: rotation = newValue; case .opacity: opacity = newValue } }
    }
    /// Every keyframe time, for the panel's keyframe strip.
    public var keyTimes: [Double] { Array(Set(Property.allCases.flatMap { self[$0].keys?.map(\.t) ?? [] })).sorted() }

    public mutating func moveKeys(from oldT: Double, to newT: Double) {
        for p in Property.allCases { self[p].moveKey(from: oldT, to: newT) }
    }

    public mutating func removeKeys(at t: Double) {
        for p in Property.allCases { self[p].removeKey(at: t) }
    }

    /// Short plain-English description of non-default properties, for the AI prompt.
    public var summary: String {
        let def = EffectControls()
        var parts: [String] = []
        func desc(_ name: String, _ p: MotionParam, _ d: Double, _ fmt: (Double) -> String) {
            if let ks = p.keys, !ks.isEmpty {
                let s = ks.sorted { $0.t < $1.t }
                if s.count == 1 { parts.append("\(name) \(fmt(s[0].v))") }
                else {
                    let eased = s.contains { $0.ease != nil && $0.ease != "linear" }
                    parts.append("\(name) \(fmt(s.first!.v))→\(fmt(s.last!.v))\(eased ? " (eased)" : "")")
                }
            } else if abs(p.value - d) > 1e-4 {
                parts.append("\(name) \(fmt(p.value))")
            }
        }
        desc("scale", scale, def.scale.value) { String(format: "%.0f%%", $0) }
        desc("x", x, def.x.value) { String(format: "%+.2f", $0) }
        desc("y", y, def.y.value) { String(format: "%+.2f", $0) }
        desc("rotation", rotation, def.rotation.value) { String(format: "%.1f°", $0) }
        desc("opacity", opacity, def.opacity.value) { String(format: "%.0f%%", $0) }
        let crops: [(String, Double)] = [("top", cropTop ?? 0), ("bottom", cropBottom ?? 0), ("left", cropLeft ?? 0), ("right", cropRight ?? 0)].filter { $0.1 > 0.05 }
        if !crops.isEmpty { parts.append("crop " + crops.map { "\($0.0) \(Int($0.1.rounded()))%" }.joined(separator: "/")) }
        if flipH == true { parts.append("flip horizontal") }
        if flipV == true { parts.append("flip vertical") }
        return parts.joined(separator: ", ")
    }
}

/// Motion on a story clip, anchored to a moment of its source (like ClipFX).
public struct ClipMotion: Codable, Equatable {
    public var asset: String
    public var source: Double
    public var motion: EffectControls
    public init(asset: String, source: Double, motion: EffectControls) { self.asset = asset; self.source = source; self.motion = motion }
}

extension Project {
    public func motion(of c: Clip) -> EffectControls? {
        clipMotion.last { $0.asset == c.assetId && $0.source >= c.srcIn - 1e-6 && $0.source < c.srcOut }?.motion
    }

    /// Replaces the clip's motion (identity removes it).
    public mutating func setMotion(_ m: EffectControls, for c: Clip) {
        clipMotion.removeAll { $0.asset == c.assetId && $0.source >= c.srcIn - 1e-6 && $0.source < c.srcOut }
        if !m.isIdentity { clipMotion.append(ClipMotion(asset: c.assetId, source: (c.srcIn + c.srcOut) / 2, motion: m)) }
    }
}

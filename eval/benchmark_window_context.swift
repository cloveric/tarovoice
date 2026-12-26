// Offline macOS Release benchmark. See docs/DEVELOPMENT.md for the build command.
// Alternate pair order so that cache warm-up or scheduling does not always favour one mode.
import Darwin
import Foundation
import QingYuCore

@main
struct WindowContextBenchmark {
    struct Samples {
        var wall = [Double]()
        var cpu = [Double]()

        static func summary(_ times: [Double]) -> String {
            let values = times.sorted()
            let n = values.count
            let mean = values.reduce(0, +) / Double(n)
            return String(format: "n=%d p50=%.3f p95=%.3f mean=%.3f ms",
                          n, values[n / 2], values[Int(ceil(Double(n) * 0.95)) - 1], mean)
        }

        func report(_ mode: String) {
            print(mode, "wall", Self.summary(wall))
            print(mode, "cpu ", Self.summary(cpu))
        }
    }

    static func main() throws {
        let file = URL(fileURLWithPath: "Sources/QingYuApp/Resources/common-words.txt")
        guard let words = CommonWords(try Data(contentsOf: file)) else { throw CocoaError(.fileReadCorruptFile) }
        CommonWords.install(words)
        let count = Int(CommandLine.arguments.dropFirst().first ?? "60") ?? 60
        guard count > 0 else { print("Use a positive iteration count."); exit(2) }

        func taught(_ name: String, _ alias: String) -> LexiconEntry {
            var entry = LexiconEntry(term: name, category: .custom, aliases: [alias])
            entry.historyAliases = entry.aliases
            return entry
        }
        let entries = [
            taught("林辰宇", "林陈宇"), taught("林晨雨", "林臣雨"), taught("方任哲", "方仁哲"),
            LexiconEntry(term: "Rivnex", category: .custom), LexiconEntry(term: "Rivnix", category: .custom)
        ] + LexiconStore.defaultEntries()
        let examples = [
            "好的，谢谢你。", "帮我把材料发给林晨宇。", "请联系房云哲。",
            "我们今天讨论了 Rivnax 的进度，下午三点再同步一次。",
            "I will call back tomorrow morning before the meeting.",
            "こんにちは、明日の打ち合わせをお願いします。",
            "帮我把 https://example.test/a 发给他，确认 345.75 元已到账。",
            "讨论一下明天的计划，一共三项工作，请先把每项的进展和未完成的部分列清楚。"
        ]
        // The worker has already intersected the visible text with the dictionary.
        let ready = SpellingContext(entries: entries, preceding: "方任哲、林晨雨和 Rivnix 的项目")
        print("terms", entries.count, "sentences", examples.count)
        for replay in [false, true] {
            var samples = [Samples(), Samples()]
            var pairedCPU = [Double]()
            var settings = AppSettings()
            for round in -4..<count {
                for (index, text) in examples.enumerated() {
                    var delta = 0.0
                    for mode in (round + index).isMultiple(of: 2) ? [0, 1] : [1, 0] {
                        let enabled = mode == 1
                        settings.useWindowContext = enabled
                        let context = enabled ? ready : SpellingContext()
                        let start = DispatchTime.now().uptimeNanoseconds
                        let cpu = clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID)
                        let out = ChineseFormatter.format(rawText: text, scene: .chat, settings: settings, entries: entries,
                                                         externalPolishedText: replay ? text : nil, context: context)
                        let used = Double(clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID) - cpu) / 1e6
                        let elapsed = Double(DispatchTime.now().uptimeNanoseconds - start) / 1e6
                        if round == -4 && enabled && index == 1 {
                            precondition(out.primaryText.contains("林晨雨"), "context did not reach the formatter")
                        }
                        if round >= 0 {
                            samples[mode].cpu.append(used)
                            samples[mode].wall.append(elapsed)
                            delta += enabled ? used : -used
                        }
                    }
                    if round >= 0 { pairedCPU.append(delta) }
                }
            }
            print(replay ? "replayed AI reply" : "local formatter")
            samples[0].report("off")
            samples[1].report("on ")
            print("paired CPU difference", Samples.summary(pairedCPU))
        }
    }
}

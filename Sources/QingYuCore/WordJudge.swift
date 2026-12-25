import Foundation

/// Asks the owner's polish model whether a corrected word is worth remembering.
/// The rules see that 打球不错 became 大球不错. That neither is a name takes someone who can read.
public enum WordJudge {
    static let instructions = """
    你帮语音输入法判断要不要记住用户刚改的词。每行是一次修改：左边是听写写出来的，右边是用户改成的。
    只记用户自己的专有名词和固定叫法：人名、产品、项目、公司、工具、行业术语。
    换个说法、改错别字、改成普通词语、只打了一半的词，都不记。
    每行回答一个要记的词：必须照抄右边里的写法，去掉跟在旁边的普通词。不用记就写 null。
    只输出 JSON 数组，个数和行数相同，不要解释。
    """

    public static func messages(for pairs: [EditPair]) -> [[String: String]] {
        func lines(_ items: [(String, String)]) -> String {
            items.enumerated().map { "\($0.offset + 1). \($0.element.0) → \($0.element.1)" }.joined(separator: "\n")
        }
        return [
            ["role": "system", "content": instructions],
            ["role": "user", "content": lines([("商会大师", "尚绘大师"), ("实验负责", "时砚负责"), ("打球不错", "大球不错"),
                                               ("cloud", "Claude"), ("实际测试", "实机测试"), ("gutuup", "GitHu"),
                                               ("yunsim", "云栖木")])],
            ["role": "assistant", "content": #"["尚绘大师","时砚",null,"Claude",null,null,"云栖木"]"#],
            ["role": "user", "content": lines(pairs.map { ($0.from, $0.to) })]
        ]
    }

    /// Nil when the reply cannot be used. Then the rules decide alone, as they do without a model.
    static func parse(_ reply: String, count: Int) -> [String?]? {
        guard let open = reply.firstIndex(of: "["), let close = reply.lastIndex(of: "]"), open < close,
              let list = try? JSONDecoder().decode([String?].self, from: Data(reply[open...close].utf8)),
              list.count == count else { return nil }
        return list.map { word in
            let word = word?.trimmingCharacters(in: .whitespacesAndNewlines)
            return word?.isEmpty == false ? word : nil
        }
    }

    /// Changes back to an old spelling are the owner's word against ours. Nobody needs to be asked.
    public static func apply(_ reply: String, to pairs: [EditPair], words: CommonWords) -> [EditPair]? {
        let open = pairs.filter { !$0.reverts }
        guard let verdicts = parse(reply, count: open.count) else { return nil }
        var next = verdicts.makeIterator()
        return pairs.map { pair in
            guard !pair.reverts, let verdict = next.next() else { return pair }
            return pair.judged(verdict, words: words)
        }
    }
}

extension EditPair {
    func judged(_ word: String?, words: CommonWords) -> EditPair {
        guard let word else { return EditPair(from: from, to: to, certain: false, ordinary: ordinary, declined: true) }
        guard word.count >= 2, word != to else {
            return EditPair(from: from, to: to, certain: word == to || certain, ordinary: ordinary)
        }
        // Only the name inside the phrase: 实验负责 and 时砚负责 leave 实验 and 时砚.
        guard let part = to.range(of: word) else { return self }
        let heard: String
        if PinyinHelper.isPureCJK(from), PinyinHelper.isPureCJK(to), from.count == to.count {
            let start = to.distance(from: to.startIndex, to: part.lowerBound)
            heard = String(Array(from)[start..<start + word.count])
        } else {
            let old = from.split(separator: " "), new = to.split(separator: " ")
            guard old.count == new.count, let i = new.firstIndex(where: { $0 == word }) else { return self }
            heard = String(old[i])
        }
        guard heard != word else { return EditPair(from: from, to: to, certain: false, ordinary: ordinary, declined: true) }
        return EditPair(from: heard, to: word, certain: true, ordinary: EditLearning.ordinary(heard, words))
    }
}

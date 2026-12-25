//! Asks the owner's polish model whether a corrected word is worth remembering.
//! The rules see that 打球不错 became 大球不错. That neither is a name takes someone who can read.

use serde_json::{json, Value};

use crate::common_words::CommonWords;
use crate::edit_learning::{ordinary, EditPair};
use crate::pinyin::PinyinHelper;

const INSTRUCTIONS: &str = "你帮语音输入法判断要不要记住用户刚改的词。每行是一次修改：左边是听写写出来的，右边是用户改成的。
只记用户自己的专有名词和固定叫法：人名、产品、项目、公司、工具、行业术语。
换个说法、改错别字、改成普通词语、只打了一半的词，都不记。
每行回答一个要记的词：必须照抄右边里的写法，去掉跟在旁边的普通词。不用记就写 null。
只输出 JSON 数组，个数和行数相同，不要解释。";

pub(crate) fn messages(pairs: &[EditPair]) -> Value {
    fn lines<'a>(items: impl Iterator<Item = (&'a str, &'a str)>) -> String {
        items.enumerate().map(|(i, (a, b))| format!("{}. {a} → {b}", i + 1)).collect::<Vec<_>>().join("\n")
    }
    let examples = [
        ("商会大师", "尚绘大师"), ("实验负责", "时砚负责"), ("打球不错", "大球不错"), ("cloud", "Claude"),
        ("实际测试", "实机测试"), ("gutuup", "GitHu"), ("yunsim", "云栖木"),
    ];
    json!([
        { "role": "system", "content": INSTRUCTIONS },
        { "role": "user", "content": lines(examples.into_iter()) },
        { "role": "assistant", "content": r#"["尚绘大师","时砚",null,"Claude",null,null,"云栖木"]"# },
        { "role": "user", "content": lines(pairs.iter().map(|p| (p.from.as_str(), p.to.as_str()))) },
    ])
}

/// None when the reply cannot be used. Then the rules decide alone, as they do without a model.
fn parse(reply: &str, count: usize) -> Option<Vec<Option<String>>> {
    let (open, close) = (reply.find('[')?, reply.rfind(']')?);
    let list: Vec<Option<String>> = serde_json::from_str(reply.get(open..=close)?).ok()?;
    (list.len() == count)
        .then(|| list.into_iter().map(|w| w.map(|w| w.trim().to_owned()).filter(|w| !w.is_empty())).collect())
}

/// Changes back to an old spelling are the owner's word against ours. Nobody needs to be asked.
pub(crate) fn apply(reply: &str, pairs: &[EditPair], words: &CommonWords) -> Option<Vec<EditPair>> {
    let mut verdicts = parse(reply, pairs.iter().filter(|p| !p.reverts).count())?.into_iter();
    Some(pairs.iter().map(|p| if p.reverts { p.clone() } else { judged(p, verdicts.next().flatten(), words) }).collect())
}

fn judged(pair: &EditPair, word: Option<String>, words: &CommonWords) -> EditPair {
    let declined = || EditPair { certain: false, declined: true, ..pair.clone() };
    let Some(word) = word else { return declined() };
    let size = word.chars().count();
    if word == pair.to || size < 2 {
        return EditPair { certain: pair.certain || word == pair.to, ..pair.clone() };
    }
    // Only the name inside the phrase: 实验负责 and 时砚负责 leave 实验 and 时砚.
    let Some(at) = pair.to.find(&word) else { return pair.clone() };
    let same_length = pair.from.chars().count() == pair.to.chars().count();
    let heard: String = if same_length && PinyinHelper::is_pure_cjk(&pair.from) && PinyinHelper::is_pure_cjk(&pair.to) {
        pair.from.chars().skip(pair.to[..at].chars().count()).take(size).collect()
    } else {
        let (old, new): (Vec<_>, Vec<_>) = (pair.from.split_whitespace().collect(), pair.to.split_whitespace().collect());
        match new.iter().position(|p| *p == word).filter(|_| old.len() == new.len()) {
            Some(i) => old[i].to_owned(),
            None => return pair.clone(),
        }
    };
    if heard == word {
        return declined();
    }
    EditPair { ordinary: ordinary(&heard, words), ..EditPair::new(heard, word, true) }
}

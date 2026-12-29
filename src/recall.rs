//! Поиск похожих фрагментов по словам. Идентификаторы 1С составлены из слов,
//! поэтому делим их на части и сравниваем начала: «цены» находит «УстановкаЦен».
use std::collections::{HashMap, HashSet};

const STOP: &str = " для или как что это где при все его если тогда конец проце функц возвр новый цикл каждо истин ложь неопр перем экспо из по не на нужно сдела добав код кода обраб отчет чтобы котор ";

/// Основы слов длиной до четырёх букв: у русских слов меняются окончания.
pub fn stems(text: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    let mut word = String::new();
    let mut prev_low = false;
    let mut flush = |w: &mut String| {
        let n = w.chars().count();
        if n >= 3 {
            let low = w.to_lowercase();
            let s: String = low.chars().take(if n > 5 { 5 } else { 3.max(n - 1) }).collect();
            if !STOP.contains(&format!(" {s} ")) {
                out.insert(s);
            }
        }
        w.clear();
    };
    for c in text.chars() {
        if !c.is_alphanumeric() || c.is_uppercase() && prev_low {
            flush(&mut word);
        }
        if c.is_alphanumeric() {
            word.push(c);
        }
        prev_low = c.is_lowercase();
    }
    flush(&mut word);
    out
}

/// Совпадение основ разной длины: «цен» и «цены».
pub fn alike(a: &str, b: &str) -> bool {
    a == b || a.starts_with(b) || b.starts_with(a)
}

pub struct Index {
    docs: Vec<HashSet<String>>,
    freq: HashMap<String, usize>,
}

impl Index {
    pub fn new<'a>(texts: impl Iterator<Item = &'a str>) -> Self {
        let docs: Vec<HashSet<String>> = texts.map(stems).collect();
        let mut freq = HashMap::new();
        for s in docs.iter().flatten() {
            *freq.entry(s.clone()).or_default() += 1;
        }
        Self { docs, freq }
    }

    /// Номера фрагментов от самого похожего. Непохожих в списке нет.
    pub fn best(&self, query: &str) -> Vec<usize> {
        let want = stems(query);
        let n = self.docs.len() as f32;
        let mut out: Vec<(usize, f32)> = self
            .docs
            .iter()
            .enumerate()
            .map(|(i, d)| {
                let s: f32 = want.iter().filter(|w| d.contains(*w)).map(|w| (1.0 + n / self.freq[w] as f32).ln()).sum();
                (i, s / (8.0 + d.len() as f32).sqrt())
            })
            .filter(|x| x.1 > 0.0)
            .collect();
        out.sort_by(|a, b| b.1.total_cmp(&a.1));
        out.into_iter().map(|x| x.0).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn splits_identifiers() {
        let s = stems("ТоварыНаСкладах.Записать()");
        assert!(["товар", "склад", "запис"].iter().all(|w| s.contains(*w)), "{s:?}");
        assert!(alike("цен", "цены"));
    }
    #[test]
    fn ranks() {
        let i = Index::new(["Процедура ЗаписатьЦены() Цены.Записать();", "Функция ОстаткиТоваров() Склад", "Процедура Печать()"].into_iter());
        assert_eq!(i.best("остатки товаров по складам")[0], 1);
        assert!(i.best("абракадабра").is_empty());
    }
}

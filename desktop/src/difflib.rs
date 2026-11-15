//! Python difflib 的 SequenceMatcher.ratio 和 get_close_matches，專案、App 名稱比對用。
//! 照 Python 的演算法寫，結果要一樣（舊版測試的例子都拿來驗）。

fn find_longest_match(a: &[char], b: &[char], alo: usize, ahi: usize, blo: usize, bhi: usize) -> (usize, usize, usize) {
    use std::collections::HashMap;
    let mut b2j: HashMap<char, Vec<usize>> = HashMap::new();
    for (j, c) in b.iter().enumerate() {
        b2j.entry(*c).or_default().push(j);
    }
    let (mut besti, mut bestj, mut bestsize) = (alo, blo, 0usize);
    let mut j2len: HashMap<usize, usize> = HashMap::new();
    for i in alo..ahi {
        let mut newj2len = HashMap::new();
        if let Some(js) = b2j.get(&a[i]) {
            for &j in js {
                if j < blo {
                    continue;
                }
                if j >= bhi {
                    break;
                }
                let k = j.checked_sub(1).and_then(|p| j2len.get(&p)).copied().unwrap_or(0) + 1;
                newj2len.insert(j, k);
                if k > bestsize {
                    besti = i + 1 - k;
                    bestj = j + 1 - k;
                    bestsize = k;
                }
            }
        }
        j2len = newj2len;
    }
    (besti, bestj, bestsize)
}

fn matching_chars(a: &[char], b: &[char]) -> usize {
    let mut queue = vec![(0, a.len(), 0, b.len())];
    let mut total = 0;
    while let Some((alo, ahi, blo, bhi)) = queue.pop() {
        let (i, j, k) = find_longest_match(a, b, alo, ahi, blo, bhi);
        if k > 0 {
            total += k;
            if alo < i && blo < j {
                queue.push((alo, i, blo, j));
            }
            if i + k < ahi && j + k < bhi {
                queue.push((i + k, ahi, j + k, bhi));
            }
        }
    }
    total
}

/// SequenceMatcher(None, a, b).ratio()
pub fn ratio(a: &str, b: &str) -> f64 {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let total = a.len() + b.len();
    if total == 0 {
        return 1.0;
    }
    2.0 * matching_chars(&a, &b) as f64 / total as f64
}

/// get_close_matches(word, possibilities, n=1, cutoff)：分數一樣時取字串比較大的，跟 Python 的 nlargest 一樣。
pub fn close_match<'a>(word: &str, possibilities: impl IntoIterator<Item = &'a String>, cutoff: f64) -> Option<String> {
    let mut best: Option<(f64, &String)> = None;
    for x in possibilities {
        let s = ratio(x, word);
        if s >= cutoff {
            let better = match best {
                None => true,
                Some((bs, bx)) => s > bs || (s == bs && x > bx),
            };
            if better {
                best = Some((s, x));
            }
        }
    }
    best.map(|(_, x)| x.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ratio_like_python() {
        assert!((ratio("abcd", "bcde") - 0.75).abs() < 1e-9);
        assert!((ratio("haretabi", "haretabe") - 0.875).abs() < 1e-9);
        assert_eq!(ratio("", ""), 1.0);
    }
}

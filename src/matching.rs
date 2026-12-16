use crate::catalog::key;

pub fn edit_distance_at_most(left: &str, right: &str, limit: usize) -> bool {
    if left == right {
        return true;
    }
    let a: Vec<char> = left.chars().collect();
    let b: Vec<char> = right.chars().collect();
    if a.len().abs_diff(b.len()) > limit {
        return false;
    }
    if a.is_empty() || b.is_empty() {
        return false;
    }
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    let mut current = vec![0; b.len() + 1];
    for (i, ca) in a.iter().enumerate() {
        current[0] = i + 1;
        let mut row_min = current[0];
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            current[j + 1] = (previous[j + 1] + 1)
                .min(current[j] + 1)
                .min(previous[j] + cost);
            if i > 0 && j > 0 && ca == &b[j - 1] && a[i - 1] == *cb {
                current[j + 1] = current[j + 1].min(previous[j - 1] + 1);
            }
            row_min = row_min.min(current[j + 1]);
        }
        if row_min > limit {
            return false;
        }
        std::mem::swap(&mut previous, &mut current);
    }
    previous[b.len()] <= limit
}

pub fn fuzzy_equal(query: &str, candidate: &str) -> bool {
    let query = key(query);
    let candidate = key(candidate);
    if query.len() < 5 || candidate.len() < 4 {
        return false;
    }
    let limit = if query.len() >= 8 && candidate.len() >= 8 {
        2
    } else {
        1
    };
    let shortest = query.len().min(candidate.len());
    if query.len().abs_diff(candidate.len()) > limit {
        return false;
    }
    edit_distance_at_most(&query, &candidate, limit)
        && shortest as f32 / query.len().max(candidate.len()) as f32 >= 0.72
}

pub fn match_score(query: &str, name: &str, search: &str) -> i32 {
    query_aliases(query)
        .into_iter()
        .map(|query| score_single(&query, name, search))
        .max()
        .unwrap_or(0)
}

fn score_single(query: &str, name: &str, search: &str) -> i32 {
    let query = key(query);
    if query.is_empty() {
        return 0;
    }
    let name_key = key(name);
    if name_key == query {
        return 10_000;
    }
    let mut best = 0;
    if name_key.starts_with(&query) {
        best = best.max(8_000 - name_key.len() as i32);
    }
    if name_key.contains(&query) {
        best = best.max(6_500 - name_key.len() as i32);
    }
    let mut tokens = name
        .split(['_', '-', ' ', '.'])
        .filter(|token| !token.is_empty());
    if tokens.any(|token| key(token) == query) {
        best = best.max(7_200);
    }
    if search.contains(&query) || key(search).contains(&query) {
        best = best.max(3_500);
    }
    if query.len() >= 5 && fuzzy_equal(&query, &name_key) {
        best = best.max(2_800 - name_key.len() as i32);
    }
    best
}

fn query_aliases(query: &str) -> Vec<String> {
    let normalized = key(query);
    let aliases = match normalized.as_str() {
        "游戏" | "游戏库" => vec!["game", "gaming", "steam", "epic"],
        "软件" | "应用" => vec!["app", "application", "software"],
        "文档" | "文件" => vec!["document", "office", "word", "pdf"],
        "图片" | "照片" | "相册" => vec!["picture", "photo", "image", "gallery"],
        "视频" | "影片" | "电影" => vec!["video", "movie", "film"],
        "音乐" | "音频" => vec!["music", "audio", "song"],
        "下载" => vec!["download", "downloader"],
        "工具" | "实用工具" => vec!["tool", "utility", "apps"],
        "开发" | "代码" | "项目" => vec!["development", "code", "programming"],
        "浏览器" => vec!["browser", "chrome", "edge", "firefox"],
        "微信" => vec!["wechat", "weixin"],
        "QQ音乐" | "qq音乐" => vec!["qq", "music"],
        "网易云音乐" => vec!["netease", "music"],
        "百度网盘" => vec!["baidu", "netdisk"],
        "阿里云盘" => vec!["aliyun", "drive"],
        "原神" => vec!["genshin", "impact"],
        "我的世界" => vec!["minecraft"],
        "逃离塔科夫" => vec!["escape", "tarkov"],
        "英雄联盟" => vec!["league", "legends"],
        "无畏契约" => vec!["valorant"],
        _ => Vec::new(),
    };
    let mut result = vec![query.to_string()];
    result.extend(aliases.into_iter().map(str::to_string));
    result
}

#[cfg(test)]
mod tests {
    use super::{fuzzy_equal, match_score};

    #[test]
    fn recognizes_small_spelling_variants() {
        assert!(fuzzy_equal("takov", "tarkov"));
        assert!(fuzzy_equal("visualstudio", "visual_studio"));
        assert!(!fuzzy_equal("tools", "steam"));
        assert!(!fuzzy_equal("main", "minecraft"));
    }

    #[test]
    fn exact_name_ranks_before_description_match() {
        let exact = match_score("rust", "rust", "development rust");
        let tagged = match_score("rust", "rustdesk", "rust remote desktop");
        assert!(exact > tagged);
        assert!(tagged > 0);
    }
}

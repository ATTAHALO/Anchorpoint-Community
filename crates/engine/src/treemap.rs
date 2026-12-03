// Squarified Treemap 布局算法（Bruls et al. 2000）
// 输入：带大小的节点列表 + 画布矩形；输出：每个节点的矩形坐标

#[derive(Debug, Clone)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Debug, Clone)]
pub struct TreemapNode {
    pub path: std::path::PathBuf,
    pub label: String,
    pub size: u64,
    pub depth: usize,
    pub rect: Rect,
    pub children: Vec<TreemapNode>,
}

pub fn layout_treemap(items: &[(String, std::path::PathBuf, u64)], canvas: Rect, min_px: f32) -> Vec<TreemapNode> {
    let total: u64 = items.iter().map(|i| i.2).sum();
    if total == 0 || canvas.w <= 0.0 || canvas.h <= 0.0 { return vec![]; }
    let area = canvas.w * canvas.h;
    let mut scaled: Vec<(String, std::path::PathBuf, u64, f32)> = items.iter()
        .map(|(l, p, s)| (l.clone(), p.clone(), *s, area * *s as f32 / total as f32))
        .collect();
    scaled.sort_by(|a, b| b.3.partial_cmp(&a.3).unwrap());

    let mut nodes: Vec<TreemapNode> = Vec::with_capacity(scaled.len());
    let mut rest = canvas;
    let mut i = 0usize;
    while i < scaled.len() {
        let (row, consumed, new_rest) = layout_row(&scaled[i..], rest);
        for (idx, r) in row {
            nodes.push(TreemapNode {
                path: scaled[idx].1.clone(),
                label: scaled[idx].0.clone(),
                size: scaled[idx].2,
                depth: 0,
                rect: shrink_if_small(r, min_px),
                children: vec![],
            });
        }
        rest = new_rest;
        i += consumed;
    }
    nodes
}

/// 把一行（列）铺满短边
fn layout_row(items: &[(String, std::path::PathBuf, u64, f32)], rest: Rect) -> (Vec<(usize, Rect)>, usize, Rect) {
    let horizontal = rest.w >= rest.h;
    let side = if horizontal { rest.h } else { rest.w };
    let mut row = Vec::new();
    let mut sum = 0f32;
    let mut best_ratio = f32::MAX;
    let mut best_k = 1usize;
    // 贪心找最接近正方形的一行
    for k in 1..=items.len() {
        let s: f32 = items[..k].iter().map(|i| i.3).sum();
        let w = s / side;
        let mut worst = 0f32;
        for it in &items[..k] {
            let h = it.3 / w;
            let r = if w > h { w / h } else { h / w };
            if r > worst { worst = r; }
        }
        if worst <= best_ratio { best_ratio = worst; best_k = k; } else { break; }
        sum = s;
    }
    let s: f32 = items[..best_k].iter().map(|i| i.3).sum();
    let thickness = s / side;
    let mut offset = 0f32;
    for (idx, it) in items[..best_k].iter().enumerate() {
        let len = it.3 / thickness;
        let r = if horizontal {
            Rect { x: rest.x, y: rest.y + offset, w: thickness, h: len }
        } else {
            Rect { x: rest.x + offset, y: rest.y, w: len, h: thickness }
        };
        row.push((idx, r));
        offset += len;
    }
    let new_rest = if horizontal {
        Rect { x: rest.x + thickness, y: rest.y, w: rest.w - thickness, h: rest.h }
    } else {
        Rect { x: rest.x, y: rest.y + thickness, w: rest.w, h: rest.h - thickness }
    };
    (row, best_k, new_rest)
}

fn shrink_if_small(r: Rect, min: f32) -> Rect {
    Rect { w: r.w.max(min), h: r.h.max(min), ..r }
}

/// 递归布局：给每个有子节点的 TreemapNode 分配子矩形
pub fn layout_children(node: &mut TreemapNode, children: &[(String, std::path::PathBuf, u64)], depth: usize, min_px: f32) {
    if children.is_empty() { return; }
    let pad = 1.0;
    let inner = Rect { x: node.rect.x + pad, y: node.rect.y + pad, w: (node.rect.w - 2.0 * pad).max(0.0), h: (node.rect.h - 2.0 * pad).max(0.0) };
    if inner.w < 4.0 || inner.h < 4.0 { return; }
    let mut kids = layout_treemap(children, inner, min_px);
    for k in &mut kids { k.depth = depth + 1; }
    node.children = kids;
}

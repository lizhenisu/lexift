//! Shared, test-only error accounting for the controlled new and old runners.
//! Both use the same generated images. No recognized text leaves the process.
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
    time::Instant,
};

#[derive(Deserialize)]
pub struct Row {
    pub file: String,
    pub language: String,
    pub text: String,
    pub split: String,
}

pub fn rows(dir: &Path, split: &str) -> Vec<Row> {
    let bytes = fs::read(dir.join(format!("{split}.json"))).expect("missing fixture");
    let rows: Vec<Row> = serde_json::from_slice(&bytes).expect("fixture format");
    let mut expected = BTreeSet::new();
    let count = match split {
        "calibration" => 17,
        "validation" => 19,
        _ => panic!("invalid split"),
    };
    for i in 0..count {
        for size in [22, 24, 34] {
            expected.insert(format!("{split}-{i}-{size}.png"));
        }
    }
    for row in &rows {
        assert!(row.split == split && expected.remove(&row.file));
        assert!(!row.text.is_empty() && row.text.len() < 1024);
    }
    assert!(expected.is_empty());
    rows
}

pub fn distance(a: &str, b: &str) -> usize {
    let expected: Vec<_> = b.chars().collect();
    let mut row: Vec<usize> = (0..=expected.len()).collect();
    for x in a.chars() {
        let mut diagonal = row[0];
        row[0] += 1;
        for (j, &y) in expected.iter().enumerate() {
            let old = row[j + 1];
            row[j + 1] = (old + 1)
                .min(row[j] + 1)
                .min(diagonal + usize::from(x != y));
            diagonal = old;
        }
    }
    *row.last().unwrap()
}

#[derive(Default)]
struct Counters {
    count: usize,
    chars: usize,
    edits: usize,
    exact: usize,
    times: Vec<u64>,
}
impl Counters {
    fn add(&mut self, n: usize, err: usize, us: u64) {
        self.chars += n;
        self.edits += err;
        self.exact += usize::from(err == 0);
        self.times.push(us);
        self.count += 1;
    }
    fn report(mut self) -> Value {
        self.times.sort_unstable();
        json!({
            "images":self.count,
            "chars":self.chars,
            "edits":self.edits,
            "cer":self.edits as f64 / self.chars as f64,
            "exact":self.exact,
            "median_us":self.times[(self.count-1)/2],
            "p95_us":self.times[(self.count*95).div_ceil(100)-1],
        })
    }
}

pub fn measure(dir: &Path, mut recognize: impl FnMut(&image::RgbaImage) -> String) -> Value {
    let mut bins: BTreeMap<String, Counters> = BTreeMap::new();
    let mut detail = Vec::new();
    for row in rows(dir, "validation") {
        let img = image::open(dir.join(&row.file))
            .expect("fixture")
            .into_rgba8();
        let now = Instant::now();
        let text = recognize(&img);
        let us = now.elapsed().as_micros() as u64;
        let chars = row.text.chars().count();
        let err = distance(&text, &row.text);
        let mut categories = vec!["all", &row.language];
        if row.file.ends_with("-22.png") {
            categories.push("blur22")
        } else if row.file.ends_with("-34.png") {
            categories.push("clear34")
        } else {
            categories.push("clear24")
        }
        if row.language == "mixed"
            && row
                .text
                .chars()
                .any(|c| ('\u{ac00}'..='\u{d7af}').contains(&c))
        {
            categories.push("mixed-korean")
        }
        if row.file.starts_with("validation-14-") {
            categories.push("continuous")
        }
        if row.file.starts_with("validation-17-") {
            categories.push("punctuation")
        }
        if chars <= 3 {
            categories.push("up-to-three")
        }
        for name in categories {
            bins.entry(name.to_owned()).or_default().add(chars, err, us)
        }
        detail.push(json!({"fixture":row.file,"chars":chars,"edits":err,"us":us}));
    }
    let groups: BTreeMap<_, _> = bins
        .into_iter()
        .map(|(name, value)| (name, value.report()))
        .collect();
    json!({"groups":groups,"cases":detail})
}

pub fn benchmark(dir: &Path, mut scan: impl FnMut(&image::RgbaImage, bool) -> String) -> Value {
    let mut cases = Vec::new();
    for id in ["one", "ten", "twenty-eight", "variable", "tall", "repeated"] {
        let img = image::open(dir.join(format!("{id}.png")))
            .expect("fixture")
            .into_rgba8();
        let expected = fs::read_to_string(dir.join(format!("{id}.txt"))).expect("labels");
        let mut times = Vec::new();
        let mut first = None;
        for round in 0..6 {
            let start = Instant::now();
            let text = scan(&img, round == 0);
            times.push(start.elapsed().as_micros() as u64);
            if let Some(initial) = &first {
                assert!(initial == &text, "unstable repeated inference");
            } else {
                first = Some(text);
            }
        }
        let text = first.unwrap();
        times[1..].sort_unstable();
        let compact = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
        cases.push(json!({
            "id":id,"width":img.width(),"height":img.height(),
            "reload_us":times[0],"warm_median_us":times[3],"warm_max_us":times[5],
            "chars":expected.chars().count(),"edits":distance(&text,&expected),
            "edits_without_whitespace":distance(&compact(&text),&compact(&expected)),
            "distinct_rows":text.lines().collect::<BTreeSet<_>>().len(),
            "rows":text.lines().count(),"expected_rows":expected.lines().count(),
        }));
    }
    json!(cases)
}

#[cfg(test)]
mod tests {
    use super::{render, Segment};

    #[test]
    fn preserves_punctuation_and_timestamp_boundaries() {
        let data = vec![
            Segment {
                start: 1250,
                end: 2000,
                text: " Hello,\nworld! ".into(),
            },
            Segment {
                start: 2000,
                end: 62500,
                text: " How are you? ".into(),
            },
        ];
        let (srt, text) = render(&data);
        assert!(srt.contains("00:00:01,250 --> 00:00:02,000"));
        assert!(srt.contains("00:01:02,500"));
        assert_eq!(text, "Hello, world! How are you?");
    }
}

pub struct Segment {
    pub start: u64,
    pub end: u64,
    pub text: String,
}

fn stamp(ms: u64) -> String {
    format!(
        "{:02}:{:02}:{:02},{:03}",
        ms / 3_600_000,
        ms / 60_000 % 60,
        ms / 1000 % 60,
        ms % 1000
    )
}

pub fn render(segments: &[Segment]) -> (String, String) {
    let mut subtitles = String::new();
    let mut plain = Vec::new();
    for segment in segments {
        let text = segment
            .text
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if text.is_empty() {
            continue;
        }
        plain.push(text);
        subtitles.push_str(&format!(
            "{}\n{} --> {}\n{}\n\n",
            plain.len(),
            stamp(segment.start),
            stamp(segment.end),
            plain.last().unwrap()
        ));
    }
    (subtitles, plain.join(" "))
}

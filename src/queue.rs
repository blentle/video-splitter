use std::collections::VecDeque;

#[derive(Default)]
pub struct Queue {
    waiting: VecDeque<usize>,
    running: usize,
}

impl Queue {
    pub fn push(&mut self, task: usize) {
        self.waiting.push_back(task);
    }

    pub fn waiting(&self) -> impl Iterator<Item = &usize> {
        self.waiting.iter()
    }

    pub fn start(&mut self, limit: usize) -> Vec<usize> {
        let available = limit.saturating_sub(self.running).min(self.waiting.len());
        self.running += available;
        self.waiting.drain(..available).collect()
    }

    pub fn finish(&mut self) {
        self.running -= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::Queue;

    #[test]
    fn fills_capacity_in_order_and_obeys_new_limit() {
        let mut queue = Queue::default();
        for video in 0..8 {
            queue.push(video);
        }
        assert_eq!(queue.start(5), vec![0, 1, 2, 3, 4]);
        queue.finish();
        assert!(queue.start(4).is_empty());
        queue.finish();
        assert_eq!(queue.start(4), vec![5]);
        assert_eq!(queue.waiting().copied().collect::<Vec<_>>(), vec![6, 7]);
    }
}

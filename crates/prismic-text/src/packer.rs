/// 높이가 비슷한 글리프를 한 줄(shelf)에 왼쪽부터 채운다. 줄에 자리가 없으면 아래에 새 줄을 연다.
#[derive(Debug)]
pub(crate) struct ShelfPacker {
    width_px: u32,
    height_px: u32,
    shelves: Vec<Shelf>,
}

#[derive(Debug, Clone, Copy)]
struct Shelf {
    y_px: u32,
    height_px: u32,
    used_width_px: u32,
}

impl ShelfPacker {
    pub(crate) fn new(width_px: u32, height_px: u32) -> Self {
        Self {
            width_px,
            height_px,
            shelves: Vec::new(),
        }
    }

    /// 자리가 없으면 `None`이다.
    pub(crate) fn allocate(&mut self, width_px: u32, height_px: u32) -> Option<[u32; 2]> {
        if width_px > self.width_px {
            return None;
        }
        // 키가 같거나 조금 큰 줄에만 넣어서 작은 글리프가 큰 줄을 낭비하지 않게 한다.
        let fits = |shelf: &&mut Shelf| {
            shelf.height_px >= height_px
                && shelf.height_px <= height_px + height_px / 4 + 1
                && shelf.used_width_px + width_px <= self.width_px
        };
        if let Some(shelf) = self.shelves.iter_mut().find(fits) {
            let x_px = shelf.used_width_px;
            shelf.used_width_px += width_px;
            return Some([x_px, shelf.y_px]);
        }
        let y_px = self
            .shelves
            .last()
            .map_or(0, |shelf| shelf.y_px + shelf.height_px);
        if y_px + height_px > self.height_px {
            return None;
        }
        self.shelves.push(Shelf {
            y_px,
            height_px,
            used_width_px: width_px,
        });
        Some([0, y_px])
    }

    pub(crate) fn clear(&mut self) {
        self.shelves.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_a_shelf_left_to_right_then_opens_a_new_one() {
        let mut packer = ShelfPacker::new(10, 10);
        assert_eq!(packer.allocate(4, 3), Some([0, 0]));
        assert_eq!(packer.allocate(4, 3), Some([4, 0]));
        assert_eq!(packer.allocate(4, 3), Some([0, 3]));
    }

    #[test]
    fn much_shorter_glyph_opens_its_own_shelf() {
        let mut packer = ShelfPacker::new(10, 20);
        assert_eq!(packer.allocate(2, 8), Some([0, 0]));
        assert_eq!(packer.allocate(2, 2), Some([0, 8]));
        assert_eq!(packer.allocate(2, 8), Some([2, 0]));
    }

    #[test]
    fn full_packer_refuses_until_cleared() {
        let mut packer = ShelfPacker::new(4, 4);
        assert_eq!(packer.allocate(4, 4), Some([0, 0]));
        assert_eq!(packer.allocate(1, 1), None);
        assert_eq!(packer.allocate(5, 1), None);
        packer.clear();
        assert_eq!(packer.allocate(1, 1), Some([0, 0]));
    }
}

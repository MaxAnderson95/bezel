//! The remote desktop as RGBA the app draws. Publish the back buffer itself. The next partial
//! update repairs the recycled buffer; a full update can overwrite it directly.

use ironrdp_pdu::geometry::{InclusiveRectangle as Region, Rectangle};
use rune_image::Pixels;
use smallvec::SmallVec;

const MAX_REGIONS: usize = 8;

pub(crate) struct Framebuffer {
    pixels: Pixels,
    back: Vec<u8>,
    width: u16,
    height: u16,
    /// While pending, these changes are in `back`. After publish, the recycled buffer
    /// needs the same regions copied back from the published frame.
    damage: SmallVec<[Region; MAX_REGIONS]>,
    pending: bool,
}

impl Framebuffer {
    pub fn new(pixels: Pixels) -> Self {
        Self {
            pixels,
            back: Vec::new(),
            width: 0,
            height: 0,
            damage: SmallVec::new(),
            pending: false,
        }
    }

    /// Applies tightly packed `0x00RRGGBB` pixels for `region` of a `width` by `height`
    /// desktop. Returns true when the desktop changed size.
    pub fn apply(&mut self, width: u16, height: u16, region: Region, packed: &[u32]) -> bool {
        let resized = (width, height) != (self.width, self.height);
        let len = usize::from(width) * usize::from(height) * 4;
        if resized {
            self.width = width;
            self.height = height;
            self.back.clear();
            self.back.resize(len, 0);
            // Clearing the desktop also changes pixels outside the update.
            self.damage.clear();
            self.damage.push(Region {
                left: 0,
                top: 0,
                right: width - 1,
                bottom: height - 1,
            });
        } else if !self.pending {
            if packed.len() == len / 4 {
                self.back.resize(len, 0);
            } else {
                self.pixels.with_rgba(|_, _, front| {
                    if self.back.len() == len {
                        for stale in &self.damage {
                            repair(&mut self.back, front, width, stale);
                        }
                    } else {
                        // Rune can return an empty buffer while a renderer still holds a frame.
                        self.back.clear();
                        self.back.extend_from_slice(front);
                    }
                });
            }
            self.damage.clear();
        }
        blit(&mut self.back, width, &region, packed);
        if !resized && !self.damage.contains(&region) {
            if self.damage.len() == MAX_REGIONS {
                let bounds = Region::union_all(&self.damage).union(&region);
                self.damage.clear();
                self.damage.push(bounds);
            } else {
                self.damage.push(region);
            }
        }
        self.pending = true;
        resized
    }

    pub fn size(&self) -> (u16, u16) {
        (self.width, self.height)
    }

    pub fn publish(&mut self) {
        if !self.pending {
            return;
        }
        if self.damage.len() > 1 {
            // Avoid extra row copies for dense or overlapping updates. Split the repair
            // only when it saves more than half the bounding box.
            let bounds = Region::union_all(&self.damage);
            if area(&bounds) <= 2 * self.damage.iter().map(area).sum::<u64>() {
                self.damage.clear();
                self.damage.push(bounds);
            }
        }
        self.back = self
            .pixels
            .replace(self.width.into(), self.height.into(), std::mem::take(&mut self.back));
        self.pending = false;
    }
}

fn area(region: &Region) -> u64 {
    u64::from(region.width()) * u64::from(region.height())
}

fn repair(back: &mut [u8], front: &[u8], width: u16, region: &Region) {
    let stride = usize::from(width) * 4;
    let rows = usize::from(region.top) * stride..(usize::from(region.bottom) + 1) * stride;
    if region.width() == width {
        back[rows.clone()].copy_from_slice(&front[rows]);
    } else {
        let columns = usize::from(region.left) * 4..(usize::from(region.right) + 1) * 4;
        for (dst, src) in back[rows.clone()]
            .chunks_exact_mut(stride)
            .zip(front[rows].chunks_exact(stride))
        {
            dst[columns.clone()].copy_from_slice(&src[columns.clone()]);
        }
    }
}

fn blit(back: &mut [u8], width: u16, region: &Region, packed: &[u32]) {
    let row_pixels = usize::from(region.width());
    let first = (usize::from(region.top) * usize::from(width) + usize::from(region.left)) * 4;
    for (row, source) in packed.chunks_exact(row_pixels).enumerate() {
        let start = first + row * usize::from(width) * 4;
        let target = &mut back[start..start + row_pixels * 4];
        for (rgba, pixel) in target.as_chunks_mut::<4>().0.iter_mut().zip(source) {
            let [b, g, r, _] = pixel.to_le_bytes();
            *rgba = [r, g, b, 255];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn region(left: u16, top: u16, right: u16, bottom: u16) -> Region {
        Region {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn regions_land_in_place_as_opaque_rgba() {
        let pixels = Pixels::new();
        let mut fb = Framebuffer::new(pixels.clone());
        assert!(fb.apply(
            3,
            2,
            Region {
                left: 0,
                top: 0,
                right: 2,
                bottom: 1
            },
            &[0; 6]
        ));
        assert!(!fb.apply(
            3,
            2,
            Region {
                left: 1,
                top: 1,
                right: 2,
                bottom: 1
            },
            &[0x112233, 0x445566]
        ));
        fb.publish();
        let (w, h, rgba) = pixels.to_rgba().unwrap();
        assert_eq!((w, h), (3, 2));
        assert_eq!(&rgba[12..16], &[0, 0, 0, 255]);
        assert_eq!(&rgba[16..24], &[0x11, 0x22, 0x33, 255, 0x44, 0x55, 0x66, 255]);
    }

    #[test]
    fn publishing_twice_keeps_every_update() {
        let pixels = Pixels::new();
        let mut fb = Framebuffer::new(pixels.clone());
        fb.apply(
            2,
            1,
            Region {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
            &[0xFF0000],
        );
        fb.publish();
        fb.apply(
            2,
            1,
            Region {
                left: 1,
                top: 0,
                right: 1,
                bottom: 0,
            },
            &[0x00FF00],
        );
        fb.publish();
        assert_eq!(pixels.to_rgba().unwrap().2, vec![255, 0, 0, 255, 0, 255, 0, 255]);
    }

    #[test]
    fn disjoint_updates_in_one_batch_survive_recycling() {
        let pixels = Pixels::new();
        let mut fb = Framebuffer::new(pixels.clone());
        fb.apply(5, 4, region(0, 0, 4, 3), &[0; 20]);
        fb.publish();
        fb.apply(5, 4, region(1, 2, 1, 3), &[0xFF0000; 2]);
        fb.apply(5, 4, region(3, 0, 3, 1), &[0x00FF00; 2]);
        fb.publish();
        assert_eq!(fb.damage.iter().map(area).sum::<u64>(), 4);
        fb.apply(5, 4, region(0, 0, 0, 0), &[0x0000FF]);
        fb.publish();
        let rgba = pixels.to_rgba().unwrap().2;
        for (i, px) in rgba.as_chunks::<4>().0.iter().enumerate() {
            let expected = match (i % 5, i / 5) {
                (0, 0) => [0, 0, 255, 255],
                (1, 2 | 3) => [255, 0, 0, 255],
                (3, 0 | 1) => [0, 255, 0, 255],
                _ => [0, 0, 0, 255],
            };
            assert_eq!(*px, expected);
        }
    }

    #[test]
    fn batched_updates_match_an_unrecycled_desktop() {
        let pixels = Pixels::new();
        let mut fb = Framebuffer::new(pixels.clone());
        let mut expected = [[0; 4]; 32 * 16];
        let mut color = 0;
        let mut batch = |regions: &[Region]| {
            for r in regions {
                color += 1;
                let mut packed = Vec::new();
                for y in r.top..=r.bottom {
                    for x in r.left..=r.right {
                        packed.push(u32::from_be_bytes([0, color, x as u8, y as u8]));
                        expected[usize::from(y * 32 + x)] = [color, x as u8, y as u8, 255];
                    }
                }
                fb.apply(32, 16, r.clone(), &packed);
                assert!(!fb.damage.spilled());
            }
            fb.publish();
            assert_eq!(pixels.to_rgba().unwrap().2, expected.as_flattened());
            fb.damage.len()
        };

        let full = || region(0, 0, 31, 15);
        let origin = || region(0, 0, 0, 0);
        let far = || region(28, 12, 31, 15);
        batch(&[full()]);
        assert_eq!(batch(&[origin(), far(), origin()]), 2);
        batch(&[]);
        assert_eq!(batch(&[region(2, 2, 7, 8), region(4, 6, 11, 9)]), 1);
        let scattered: Vec<_> = (0..16).map(|i| region(2 * i, i, 2 * i, i)).collect();
        batch(&scattered);
        batch(&[region(1, 8, 3, 8)]);
        pixels
            .with_rgba(|_, _, old| {
                let snapshot = old.to_vec();
                batch(&[origin(), far()]);
                batch(&[region(12, 4, 15, 7)]);
                assert_eq!(old, snapshot);
            })
            .unwrap();
        batch(&[far(), full(), origin()]);
        batch(&[far(), origin()]);
        batch(&[full()]);
        batch(&[region(1, 8, 3, 8)]);
    }

    #[test]
    fn a_reader_can_hold_an_old_frame_across_recycling_and_resize() {
        let pixels = Pixels::new();
        let mut fb = Framebuffer::new(pixels.clone());
        let one = Region {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        fb.apply(
            2,
            2,
            Region {
                right: 1,
                bottom: 1,
                ..one
            },
            &[0xFFFFFF; 4],
        );
        fb.publish();
        pixels
            .with_rgba(|_, _, old| {
                fb.apply(2, 2, one.clone(), &[0]);
                fb.publish();
                fb.apply(
                    2,
                    2,
                    Region {
                        left: 1,
                        right: 1,
                        top: 1,
                        bottom: 1,
                    },
                    &[0],
                );
                fb.publish();
                assert_eq!(old, &[255; 16]);
                assert_eq!(
                    pixels.to_rgba().unwrap().2,
                    [0, 0, 0, 255, 255, 255, 255, 255, 255, 255, 255, 255, 0, 0, 0, 255]
                );
            })
            .unwrap();
        // Same byte length as the old frame, different stride. Untouched pixels must clear
        // in both buffers, including after the first partial update at the new size.
        fb.apply(4, 1, one.clone(), &[0xFF0000]);
        fb.publish();
        fb.apply(
            4,
            1,
            Region {
                left: 3,
                right: 3,
                ..one
            },
            &[0x0000FF],
        );
        fb.publish();
        assert_eq!(
            pixels.to_rgba().unwrap().2,
            [255, 0, 0, 255, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 255, 255]
        );
    }

    #[test]
    fn a_new_size_starts_from_a_cleared_desktop() {
        let pixels = Pixels::new();
        let mut fb = Framebuffer::new(pixels.clone());
        fb.apply(
            1,
            1,
            Region {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
            &[0xFFFFFF],
        );
        assert!(fb.apply(
            2,
            1,
            Region {
                left: 1,
                top: 0,
                right: 1,
                bottom: 0
            },
            &[0x0000FF]
        ));
        fb.publish();
        assert_eq!(pixels.to_rgba().unwrap().2, vec![0, 0, 0, 0, 0, 0, 255, 255]);
    }
}

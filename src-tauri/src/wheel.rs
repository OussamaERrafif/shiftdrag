use crate::catalog::{self, Engines, Mode, Operation};
use serde::Serialize;
use std::{collections::HashSet, path::PathBuf};

pub const PAGE_SIZE: usize = 8;
pub const WIDTH: f64 = 400.0;
pub const HEIGHT: f64 = 480.0;
pub const CENTER: f64 = 190.0;

#[derive(Default)]
pub struct ShortcutGate(HashSet<u32>);

impl ShortcutGate {
    pub fn accept(&mut self, key: u32, pressed: bool) -> bool {
        if pressed {
            self.0.insert(key)
        } else {
            self.0.remove(&key);
            false
        }
    }
}

pub fn hit(x: f64, y: f64, count: usize) -> Option<usize> {
    let x = x - CENTER;
    let y = y - CENTER;
    if count == 0 || !(78.0..=170.0).contains(&x.hypot(y)) {
        return None;
    }
    let step = 360.0 / count as f64;
    let angle = (y.atan2(x).to_degrees() + 90.0 + step / 2.0).rem_euclid(360.0);
    Some((angle / step) as usize % count)
}

#[derive(Clone, Serialize)]
pub struct Wheel {
    pub files: Vec<PathBuf>,
    pub mode: Mode,
    pub external: bool,
    pub glass: bool,
    pub page: usize,
    pub revision: u64,
    operations: Vec<Operation>,
}

impl Wheel {
    pub fn new(
        mode: Mode,
        files: Vec<PathBuf>,
        external: bool,
        glass: bool,
        revision: u64,
        engines: &Engines,
    ) -> Self {
        let operations = catalog::operations(&files, mode, engines);
        Self {
            files,
            mode,
            external,
            glass,
            page: 0,
            revision,
            operations,
        }
    }

    pub fn update_mode(&mut self, mode: Mode, engines: &Engines) -> bool {
        if self.mode == mode {
            return false;
        }
        self.mode = mode;
        self.rebuild(engines);
        true
    }

    pub fn bind(&mut self, files: Vec<PathBuf>, engines: &Engines) -> bool {
        if self.files == files {
            return false;
        }
        self.files = files;
        self.rebuild(engines);
        true
    }

    fn rebuild(&mut self, engines: &Engines) {
        self.operations = catalog::operations(&self.files, self.mode, engines);
        self.page = 0;
        self.revision += 1;
    }

    pub fn pages(&self) -> usize {
        self.operations.len().div_ceil(PAGE_SIZE).max(1)
    }

    pub fn change_page(&mut self, direction: i32) -> bool {
        let pages = self.pages();
        if pages < 2 {
            return false;
        }
        self.page = (self.page as i32 + direction.signum()).rem_euclid(pages as i32) as usize;
        self.revision += 1;
        true
    }

    pub fn current(&self) -> &[Operation] {
        let start = self.page * PAGE_SIZE;
        &self.operations[start..(start + PAGE_SIZE).min(self.operations.len())]
    }
}

use std::{error::Error, future::Future};

use chrono::NaiveDateTime;

pub mod intraday;
pub mod sina;
pub mod widget;

const GRAMS_PER_TROY_OUNCE: f64 = 31.1034768;

pub trait QuoteSource {
    fn fetch(&self) -> impl Future<Output = Result<QuoteBatch, SourceError>> + Send;
}

pub type SourceError = Box<dyn Error + Send + Sync>;

pub struct QuoteBatch {
    pub raw: String,
    pub au9999: Result<Quote, String>,
    pub xau: Result<Quote, String>,
    pub usd_cny: Result<Quote, String>,
}

#[derive(Debug)]
pub struct Quote {
    pub latest: f64,
    pub high: f64,
    pub low: f64,
    pub reference: f64,
    pub reference_kind: ReferenceKind,
    pub quoted_at: NaiveDateTime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReferenceKind {
    PreviousClose,
    PreviousSettlement,
}

impl Quote {
    pub fn change_percent(&self) -> f64 {
        (self.latest - self.reference) / self.reference * 100.0
    }
}

pub fn xau_to_cny_per_gram(usd_per_ounce: f64, cny_per_usd: f64) -> f64 {
    usd_per_ounce * cny_per_usd / GRAMS_PER_TROY_OUNCE
}

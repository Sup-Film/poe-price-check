//! PoE Price Check: overlay เช็คราคาไอเทม Path of Exile 2.
//!
//! ส่วนที่คุยกับ Windows (จอ, เน็ต, หน้าต่าง) อยู่ใน [`win`] ที่เดียว โมดูลอื่นเป็นการคำนวณล้วน
//! ทดสอบได้โดยไม่แตะจอหรือเน็ต. [`app`] ผูกทุกอย่างเข้าด้วยกัน.

pub mod app;
pub mod client;
pub mod clip_price;
pub mod config;
pub mod expedition;
pub mod format;
pub mod geometry;
pub mod icon_match;
pub mod icon_scan;
pub mod icon_store;
pub mod image;
pub mod item_text;
pub mod keys;
pub mod leagues;
pub mod log;
pub mod matcher;
pub mod messages;
pub mod models;
pub mod ninja;
pub mod normalizer;
pub mod price_cache;
pub mod report;
pub mod repository;
pub mod scan;
pub mod specials;
pub mod text_reader;
pub mod thai_names;
pub mod trade;
pub mod view;
pub mod win;

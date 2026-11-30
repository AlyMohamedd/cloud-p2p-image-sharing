use image::{GenericImageView, ImageBuffer, Rgba, RgbaImage, ImageEncoder};
    use std::sync::Arc;
    use std::io::Cursor;
    use image::codecs::png::PngEncoder;
    use serde::{Serialize, Deserialize};

    #[derive(Serialize, Deserialize, Debug)]
    pub struct ImageMetadata {
        pub owner: String,
        pub allowed_user: String, 
        pub views_remaining: u32,
    }

    // --- PHASE 1: ENCRYPTION ---
    pub fn process_image_in_memory(
        cover_rgba: &Arc<RgbaImage>, 
        secret_buffer: &[u8]
    ) -> Result<Vec<u8>, String> {
        let secret_dyn = image::load_from_memory(secret_buffer)
            .map_err(|e| format!("Failed to decode secret: {}", e))?;

        let (cw, ch) = cover_rgba.dimensions();
        let secret_resized = secret_dyn.resize_exact(cw, ch, image::imageops::FilterType::Lanczos3);
        let secret_rgba = secret_resized.to_rgba8();

        let out_buf = ImageBuffer::from_fn(cw, ch, |x, y| {
            let cover_px = cover_rgba.get_pixel(x, y);
            let secret_px = secret_rgba.get_pixel(x, y);
            let mut new_channels = [0u8; 4];
            for c in 0..3 {
                new_channels[c] = (cover_px[c] & 0b11110000) | (secret_px[c] >> 4);
            }
            new_channels[3] = 255; 
            Rgba(new_channels)
        });

        let mut png_buffer = Vec::new();
        let mut cursor = Cursor::new(&mut png_buffer);
        let encoder = PngEncoder::new(&mut cursor);
        encoder.write_image(&out_buf, cw, ch, image::ColorType::Rgba8).map_err(|e| e.to_string())?;

        Ok(png_buffer)
    }

    // --- NEW HELPER: Extract Secret (For Previews) ---
    // Decrypts the image WITHOUT checking permissions or decrementing counts
    pub fn extract_raw_secret(image_data: &[u8]) -> Result<Vec<u8>, String> {
        let img = image::load_from_memory(image_data)
            .map_err(|e| e.to_string())?
            .to_rgba8();
            
        let (w, h) = img.dimensions();
        let mut secret_buf = ImageBuffer::new(w, h);
        
        for (x, y, pixel) in img.enumerate_pixels() {
            let mut channels = [0u8; 4];
            for c in 0..3 {
                let bits = pixel[c] & 0b00001111;
                channels[c] = bits << 4;
            }
            channels[3] = 255;
            secret_buf.put_pixel(x, y, Rgba(channels));
        }

        let mut decrypted_secret_buf = Vec::new();
        let mut cursor = Cursor::new(&mut decrypted_secret_buf);
        let encoder = PngEncoder::new(&mut cursor);
        encoder.write_image(&secret_buf, w, h, image::ColorType::Rgba8).map_err(|e| e.to_string())?;

        Ok(decrypted_secret_buf)
    }

    // --- PHASE 2: EMBED PERMISSIONS ---
    pub fn embed_access_rights(
        image_data: &[u8], 
        owner: String, 
        allowed_user: String, 
        views: u32
    ) -> Result<Vec<u8>, String> {
        let mut img = image::load_from_memory(image_data).map_err(|e| e.to_string())?.to_rgba8();

        let meta = ImageMetadata { owner, allowed_user, views_remaining: views };
        let meta_json = serde_json::to_string(&meta).unwrap();
        let meta_bytes = meta_json.as_bytes();
        let meta_len = meta_bytes.len() as u32;

        // Hide Length
        let len_bytes = meta_len.to_le_bytes();
        img.put_pixel(0, 0, Rgba([len_bytes[0], len_bytes[1], len_bytes[2], 255]));

        // Hide Metadata
        let width = img.width();
        for (i, byte) in meta_bytes.iter().enumerate() {
            let p_idx = i as u32 + 1; 
            let x = p_idx % width;
            let y = p_idx / width;
            let mut px = img.get_pixel(x, y).clone();
            px[0] = *byte; 
            img.put_pixel(x, y, px);
        }

        let mut out_buffer = Vec::new();
        let mut cursor = Cursor::new(&mut out_buffer);
        let encoder = PngEncoder::new(&mut cursor);
        encoder.write_image(&img, img.width(), img.height(), image::ColorType::Rgba8).map_err(|e| e.to_string())?;

        Ok(out_buffer)
    }

    // --- PHASE 3: CHECK ACCESS & DECREMENT ---
    // Returns: (SecretImage, UpdatedStegoFile, RemainingViews)
    pub fn check_access_and_decrypt(
        image_data: &[u8], 
        current_user: &str
    ) -> Result<(Vec<u8>, Vec<u8>, u32), String> { 
        
        let mut img = image::load_from_memory(image_data).map_err(|e| e.to_string())?.to_rgba8();

        // 1. Read Metadata
        let len_px = img.get_pixel(0, 0);
        let meta_len = u32::from_le_bytes([len_px[0], len_px[1], len_px[2], 0]) as usize;
        let mut meta_bytes = Vec::new();
        let width = img.width();
        for i in 1..=meta_len {
            let x = (i as u32) % width;
            let y = (i as u32) / width;
            meta_bytes.push(img.get_pixel(x, y)[0]);
        }

        let meta_str = String::from_utf8(meta_bytes).map_err(|_| "Corrupt metadata")?;
        let mut meta: ImageMetadata = serde_json::from_str(&meta_str).map_err(|_| "Invalid metadata")?;

        println!("[Stego] Found Permission: {:?}", meta);

        // 2. Security Check
        if meta.allowed_user != current_user {
            return Err(format!("⛔ ACCESS DENIED! Locked for '{}'. You are '{}'.", meta.allowed_user, current_user));
        }
        if meta.views_remaining == 0 {
            return Err("⛔ ACCESS DENIED! 0 views remaining.".to_string());
        }

        // 3. Decrement Views
        meta.views_remaining -= 1;
        println!("📉 View Consumed. Remaining: {}", meta.views_remaining);

        // 4. Re-Embed Updated Metadata
        let new_meta_json = serde_json::to_string(&meta).unwrap();
        let new_meta_bytes = new_meta_json.as_bytes();
        for (i, byte) in new_meta_bytes.iter().enumerate() {
            let p_idx = i as u32 + 1;
            let x = p_idx % width;
            let y = p_idx / width;
            let mut px = img.get_pixel(x, y).clone();
            px[0] = *byte; 
            img.put_pixel(x, y, px);
        }

        // 5. Create Updated File Buffer
        let mut updated_stego_buf = Vec::new();
        let mut cursor = Cursor::new(&mut updated_stego_buf);
        let encoder = PngEncoder::new(&mut cursor);
        encoder.write_image(&img, img.width(), img.height(), image::ColorType::Rgba8).map_err(|e| e.to_string())?;

        // 6. Decrypt Secret using our helper
        let secret_bytes = extract_raw_secret(&updated_stego_buf)?;

        Ok((secret_bytes, updated_stego_buf, meta.views_remaining))
    }

    // Helper for compatibility
    pub fn decrypt_image_in_memory(_buf: &[u8]) -> Result<Vec<u8>, String> { Ok(Vec::new()) }
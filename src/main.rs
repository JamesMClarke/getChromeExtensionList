use std::collections::HashSet;
use std::io::{BufReader, BufRead};
use std::fs::File;
use regex::Regex;
use rusqlite::Connection;

// Add this struct for our database
#[derive(Debug)]
struct Extension {
    url: String,
    name: String,
    description: String,
    version: String,
    users: i64,
    extension_type: String,
    reviews_count: i64,
    rating: f64,
    category: String,
    last_updated: String,
    is_active: bool,
}

fn get_sitemap_shards() -> Result<(), Box<dyn std::error::Error>> {
    // Setup SQLite database
    let conn = Connection::open("extensions.db")?;
    conn.execute(
        "CREATE TABLE IF NOT EXISTS extensions (
            url TEXT PRIMARY KEY,
            name TEXT,
            description TEXT,
            version TEXT,
            users INTEGER,
            extension_type TEXT,
            reviews_count INTEGER,
            rating REAL,
            category TEXT,
            last_updated TEXT,
            is_active BOOLEAN,
            checked_at DATETIME DEFAULT CURRENT_TIMESTAMP
        )",
        [],
    )?;

    // Get main sitemap
    let sitemap_url = "https://chromewebstore.google.com/sitemap";
    let response = reqwest::blocking::get(sitemap_url)?;
    
    if !response.status().is_success() {
        println!("Failed to fetch sitemap: {}", response.status());
        return Ok(());
    }
    
    // Extract shard URLs using regex
    let shard_regex = Regex::new(r"<loc>(.*?)</loc>")?;
    let content = response.text()?;
    let shard_urls: Vec<_> = shard_regex.captures_iter(&content)
        .map(|cap| cap[1].to_string())
        .collect();
    
    // Process each shard
    let extension_regex = Regex::new(r"<loc>(.*?detail.*?)</loc>")?;
    
    for shard_url in shard_urls {
        println!("Fetching shard: {}", shard_url);
        let shard_response = reqwest::blocking::get(&shard_url)?;
        
        if !shard_response.status().is_success() {
            println!("Failed to fetch shard {}: {}", shard_url, shard_response.status());
            continue;
        }
        
        println!("Successfully fetched shard: {}", shard_url);
        let shard_content = shard_response.text()?;
        
        // Extract extension URLs from shard
        let extension_urls: Vec<_> = extension_regex.captures_iter(&shard_content)
            .map(|cap| cap[1].to_string())
            .collect();
        
        // Process each URL instead of writing to file
        for url in &extension_urls {
            println!("Checking URL: {}", url);
            match check_extension_url(url) {
                Ok(extension) => {
                    println!("Saving extension: {}", extension.name);
                    match conn.execute(
                        "INSERT OR REPLACE INTO extensions 
                        (url, name, description, version, users, extension_type, reviews_count, rating, category, last_updated, is_active) 
                        VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                        (&extension.url, &extension.name, &extension.description, 
                         &extension.version, &extension.users, &extension.extension_type, 
                         &extension.reviews_count, &extension.rating, &extension.category, 
                         &extension.last_updated, &extension.is_active),
                    ) {
                        Ok(_) => println!("Successfully saved to database"),
                        Err(e) => println!("Error saving to database: {}", e),
                    }
                }
                Err(e) => println!("Error processing {}: {}", url, e),
            }
        }
        
        println!("Processed {} URLs from shard", extension_urls.len());
    }
    
    Ok(())
}

fn count_unique_urls() -> Result<usize, Box<dyn std::error::Error>> {
    let conn = Connection::open("extensions.db")?;
    let count: i64 = conn.query_row(
        "SELECT COUNT(DISTINCT url) FROM extensions",
        [],
        |row| row.get(0)
    )?;
    
    Ok(count as usize)
}

fn check_extension_url(url: &str) -> Result<Extension, Box<dyn std::error::Error>> {
    // Define regex patterns first
    let name_regex = Regex::new(r#"<title>(.*?) - Chrome Web Store</title>"#)?;
    let desc_regex = Regex::new(r#"<meta name="description" content="([^"]+)"#)?;
    let version_regex = Regex::new(r#"Version</div><div[^>]*>([^<]+)"#)?;
    let users_regex = Regex::new(r#"<div class="F9iKBc">.*?([0-9,]+) users</div>"#)?;
    let type_regex = Regex::new(r#"<a class="gqpEIe FjUAcd" href="./category/(themes|extensions)">(Theme|Extension)</a>"#)?;
    let reviews_count_regex = Regex::new(r#"<p class="xJEoWe">(\d+) ratings?</p>"#)?;
    let rating_regex = Regex::new(r#"<span class="Vq0ZA">([0-9.]+)</span>"#)?;
    let category_regex = Regex::new(r#"<a class="gqpEIe bgp7Ye" href="./category/[^"]+/([^"]+)(?:/[^"]+)*"[^>]*>([^<]+)</a>"#)?;
    let last_updated_regex = Regex::new(r#"<div[^>]*>Updated</div>\s*<div[^>]*>([^<]+)</div>"#)?;

    let client = reqwest::blocking::Client::new();
    let response = client
        .get(url)
        .header("User-Agent", "Mozilla/5.0")
        .send()?;

    let final_url = response.url().to_string();
    println!("Final URL: {}", final_url);
    
    // Check if it's a theme
    let is_theme = final_url.contains("/themes/");
    if is_theme {
        println!("Skipping theme: {}", final_url);
        return Ok(Extension {
            url: url.to_string(),
            name: String::new(),
            description: String::new(),
            version: String::new(),
            users: 0,
            extension_type: String::new(),
            reviews_count: 0,
            rating: 0.0,
            category: String::new(),
            last_updated: String::new(),
            is_active: false,
        });
    }

    let html_content = response.text()?;
    
    let name = name_regex
        .captures(&html_content)
        .and_then(|cap| cap.get(1))
        .map(|m| m.as_str().to_string())
        .unwrap_or_default();

    // If name is blank, mark as inactive
    let is_active = !name.is_empty() && 
                   !final_url.contains("notfound") && 
                   !html_content.contains("This item is not available") &&
                   !html_content.contains("class=\"eFHPDf\"");

    println!("Is active: {}", is_active);  // Debug print

    // If extension is not available, return inactive extension
    if !is_active {
        return Ok(Extension {
            url: url.to_string(),
            name: String::new(),
            description: String::new(),
            version: String::new(),
            users: 0,
            extension_type: String::new(),
            reviews_count: 0,
            rating: 0.0,
            category: String::new(),
            last_updated: String::new(),
            is_active: false,
        });
    }

    let extension = Extension {
        url: url.to_string(),
        name,
        description: desc_regex
            .captures(&html_content)
            .and_then(|cap| cap.get(1))
            .map(|m| m.as_str().to_string())
            .unwrap_or_default(),
        version: version_regex
            .captures(&html_content)
            .and_then(|cap| cap.get(1))
            .map(|m| m.as_str().trim().to_string())
            .unwrap_or_default(),
        users: users_regex
            .captures(&html_content)
            .and_then(|cap| cap.get(1))
            .map(|m| m.as_str().replace(",", "").parse::<i64>().unwrap_or(0))
            .unwrap_or(0),
        extension_type: type_regex
            .captures(&html_content)
            .and_then(|cap| cap.get(2))
            .map(|m| m.as_str().to_string())
            .unwrap_or_default(),
        reviews_count: reviews_count_regex
            .captures(&html_content)
            .and_then(|cap| cap.get(1))
            .map(|m| m.as_str().parse::<i64>().unwrap_or(0))
            .unwrap_or(0),
        rating: rating_regex
            .captures(&html_content)
            .and_then(|cap| cap.get(1))
            .map(|m| m.as_str().parse::<f64>().unwrap_or(0.0))
            .unwrap_or(0.0),
        category: category_regex
            .captures(&html_content)
            .and_then(|cap| cap.get(2))
            .map(|m| m.as_str().trim().to_string())
            .unwrap_or_default(),
        last_updated: last_updated_regex
            .captures(&html_content)
            .and_then(|cap| cap.get(1))
            .map(|m| m.as_str().trim().to_string())
            .unwrap_or_default(),
        is_active,
    };

    Ok(extension)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    get_sitemap_shards()?;
    println!("There are {} unique extensions and themes.", count_unique_urls()?);
    Ok(())
}
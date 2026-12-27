fn main() {
    let args: Vec<String> = std::env::args().collect();
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let h = obsidian_audio::spawn_mpv(obsidian_audio::MpvOptions {
            binary: args.get(1).cloned().unwrap_or_else(|| "mpv".into()).into(),
            audio_output: Some("null".into()),
        })
        .await
        .unwrap();
        let mut input = String::new();
        use std::io::Read;
        std::io::stdin().read_to_string(&mut input).unwrap();
        for line in input.lines() {
            let cmd = line.trim();
            if cmd == "q" {
                h.quit();
                break;
            }
            let a: Vec<&str> = cmd.splitn(4, ' ').collect();
            match a[0] {
                "load" => h.load(std::path::Path::new(a[1])),
                "vol" => h.set_volume(a[1].parse().unwrap()),
                "pause" => h.toggle_pause(),
                "seek" => h.seek_by(a[1].parse().unwrap()),
                _ => {}
            }
        }
    });
}

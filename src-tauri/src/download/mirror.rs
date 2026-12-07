use reqwest::Url;

const BMCLAPI: &str = "https://bmclapi2.bangbang93.com";
const ALIYUN_MAVEN: &str = "https://maven.aliyun.com/repository/public";
const CERNET_MAVEN: &str = "https://mirrors.cernet.edu.cn";

fn with_base(base: &str, path: &str) -> String {
    format!("{}{}", base.trim_end_matches('/'), path)
}

pub fn mirror_candidates(url: &str, enabled: bool) -> Vec<String> {
    if !enabled {
        return Vec::new();
    }
    let Ok(parsed) = Url::parse(url) else {
        return Vec::new();
    };
    let host = parsed.host_str().unwrap_or("");
    let path = parsed.path();

    match host {
        "resources.download.minecraft.net" => {
            vec![with_base(BMCLAPI, &format!("/assets{path}"))]
        }
        "libraries.minecraft.net" => vec![
            with_base(BMCLAPI, &format!("/maven{path}")),
            with_base(BMCLAPI, &format!("/libraries{path}")),
        ],
        "repo.maven.apache.org" | "repo1.maven.org" if path.starts_with("/maven2/") => {
            let tail = path.trim_start_matches("/maven2");
            vec![
                with_base(ALIYUN_MAVEN, &format!("/repository/public{tail}")),
                with_base(CERNET_MAVEN, &format!("/maven{tail}")),
            ]
        }
        "maven.minecraftforge.net" | "maven.fabricmc.net" | "files.minecraftforge.net" => {
            vec![with_base(BMCLAPI, &format!("/maven{path}"))]
        }
        "maven.neoforged.net" if path.starts_with("/releases/") => {
            let tail = path.trim_start_matches("/releases/");
            vec![with_base(BMCLAPI, &format!("/maven/{tail}"))]
        }
        "meta.fabricmc.net" => vec![with_base(BMCLAPI, &format!("/fabric-meta{path}"))],
        "piston-meta.mojang.com" | "launchermeta.mojang.com" | "launcher.mojang.com"
        | "piston-data.mojang.com" => vec![with_base(BMCLAPI, path)],
        _ => Vec::new(),
    }
}

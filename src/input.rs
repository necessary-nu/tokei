use std::{error::Error, fs::File, io::Read, str::FromStr};

use tokei::{DuplicationReport, FidelityDepth, LanguageMap, Languages, MachineOutput};

// [spec:tokei:def:cli+1]
// [spec:tokei:req:cli.serialization+2]
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Format {
    Json,
}

impl Format {
    // [spec:tokei:req:cli.serialization+2]
    pub fn parse(input: &str) -> Option<LanguageMap> {
        if input.is_empty() {
            return None;
        }
        serde_json::from_str::<MachineOutput>(input)
            .ok()
            .map(|output| output.languages)
    }

    // [spec:tokei:req:cli.serialization+2]
    pub fn print(
        &self,
        languages: &Languages,
        fidelity_depth: Option<FidelityDepth>,
        duplication: Option<&DuplicationReport>,
    ) -> Result<String, Box<dyn Error>> {
        let output = MachineOutput::from_languages(languages, fidelity_depth, duplication);

        match *self {
            Format::Json => Ok(serde_json::to_string(&output)?),
        }
    }
}

// [spec:tokei:req:cli.serialization+2]
impl FromStr for Format {
    type Err = String;

    fn from_str(format: &str) -> Result<Self, Self::Err> {
        match format {
            "json" => Ok(Format::Json),
            format => Err(format!(
                "{:?} is not a supported serialization format (supported: json)",
                format
            )),
        }
    }
}

// [spec:tokei:req:cli.serialization+2]
pub fn add_input(input: &str, languages: &mut Languages) -> bool {
    let map = match File::open(input) {
        Ok(mut file) => {
            let mut contents = String::new();
            if file.read_to_string(&mut contents).is_err() {
                return false;
            }
            Format::parse(&contents)
        }
        Err(_) => {
            if input == "stdin" {
                let mut stdin = std::io::stdin();
                let mut buffer = String::new();

                let _ = stdin.read_to_string(&mut buffer);
                Format::parse(&buffer)
            } else {
                Format::parse(input)
            }
        }
    };

    if let Some(map) = map {
        *languages += map;
        true
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use tokei::Config;

    use super::*;

    // [spec:tokei:req:cli.serialization+2/test]
    #[test]
    fn formatting_print_matches_parse() {
        let data_dir = Path::new("tests").join("data");
        let mut langs = Languages::new();
        langs.get_statistics(&[data_dir], &[], &Config::default());

        let serialized = Format::Json
            .print(&langs, None, None)
            .expect("Failed serializing JSON");
        let deserialized = Format::parse(&serialized).expect("Failed deserializing JSON");
        assert_eq!(*langs, deserialized);

        assert_eq!(Format::from_str("json"), Ok(Format::Json));
        assert!(Format::from_str("yaml").is_err());
        assert!(Format::from_str("cbor").is_err());
        assert!(Format::parse("").is_none());
    }
}

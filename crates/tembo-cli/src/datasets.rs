use tembo_core::{ExternalDataset, ExternalDatasetFormat, TemboError};

pub(crate) fn parse_dataset_spec(spec: &str) -> Result<ExternalDataset, TemboError> {
    let mut name = None;
    let mut format = None;
    let mut path = None;

    for part in spec.split(',') {
        let (key, value) = part
            .split_once('=')
            .ok_or_else(|| TemboError::InvalidDatasetSpec(spec.to_string()))?;
        match key.trim() {
            "name" => name = Some(value.trim().to_string()),
            "format" => format = Some(ExternalDatasetFormat::parse(value.trim())?),
            "path" => path = Some(value.trim().to_string()),
            _ => return Err(TemboError::InvalidDatasetSpec(spec.to_string())),
        }
    }

    let name = name.ok_or_else(|| TemboError::InvalidDatasetSpec(spec.to_string()))?;
    let format = format.ok_or_else(|| TemboError::InvalidDatasetSpec(spec.to_string()))?;
    let path = path.ok_or_else(|| TemboError::InvalidDatasetSpec(spec.to_string()))?;

    Ok(ExternalDataset::new(name, path, format))
}

#[cfg(test)]
mod tests {
    use tembo_core::ExternalDatasetFormat;

    use super::parse_dataset_spec;

    #[test]
    fn parses_dataset_spec() {
        let dataset =
            parse_dataset_spec("name=people,format=csv,path=/tmp/people.csv").expect("dataset");

        assert_eq!(dataset.name, "people");
        assert_eq!(dataset.path, "/tmp/people.csv");
        assert_eq!(dataset.format, ExternalDatasetFormat::Csv);
    }

    #[test]
    fn rejects_invalid_dataset_spec() {
        assert!(parse_dataset_spec("name=people,path=/tmp/people.csv").is_err());
    }

    #[test]
    fn rejects_removed_memory_json_dataset_spec() {
        assert!(
            parse_dataset_spec("name=memory,format=memory-json,path=/tmp/dialogues.json").is_err()
        );
    }
}

use crate::dna;
use anyhow::Result;
use std::{io::Write, path::Path};

pub(crate) fn run_dna<W: Write>(writer: &mut W, path: &Path) -> Result<()> {
    let report = dna::analyze(path).map_err(|e| anyhow::anyhow!("DNA analysis failed: {e}"))?;
    report
        .render(writer)
        .map_err(|e| anyhow::anyhow!("DNA render failed: {e}"))?;
    Ok(())
}

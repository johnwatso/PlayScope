#!/usr/bin/env python3
"""Refresh the shared, offline-fallback provider location snapshot."""
import argparse
import json
from pathlib import Path
import sys
sys.path.insert(0, str(Path(__file__).resolve().parents[1]/'web'))
from region_data import fetch, generate, GCP, VULTR

if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--gcp-file', type=Path)
    parser.add_argument('--vultr-file', type=Path)
    parser.add_argument('--output', type=Path, default=Path(__file__).resolve().parents[1]/'web/regions.tsv')
    args = parser.parse_args()
    cloud = json.loads(args.gcp_file.read_text() if args.gcp_file else fetch(GCP))
    feed = args.vultr_file.read_text() if args.vultr_file else fetch(VULTR)
    content = generate(cloud, feed)
    temporary = args.output.with_suffix('.tmp')
    temporary.write_text(content, encoding='utf-8')
    temporary.replace(args.output)
    print(f'Wrote {sum(not line.startswith("#") for line in content.splitlines())} provider networks to {args.output}')

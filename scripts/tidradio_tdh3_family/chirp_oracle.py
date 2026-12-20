"""The TD-H3 Plus's channels through the beta of CHIRP's tdh8.py, against ours.

    CHIRP_SRC=<checkout> TDH8_BETA=<tdh8.py> python3.12 -I chirp_oracle.py <oracle-dir>

Run the Rust half first (`tidradio_tdh8::oracle::plus_channels`). Proves our
channel bytes match the beta's, nothing about the radio.
"""
import importlib.util, os, sys
from pathlib import Path


def load(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m


sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'tidradio_tdh8_family'))
fam = load('family_oracle', Path(__file__).resolve().parents[1] / 'tidradio_tdh8_family' / 'chirp_oracle.py')
from chirp import directory  # noqa: E402
directory.DRV_TO_RADIO.clear()
directory.RADIO_TO_DRV.clear()
beta = load('tdh8_beta', os.environ['TDH8_BETA'])
n, bad = fam.channels(os.path.join(sys.argv[1], 'tidradio_tdh3plus'), beta.TDH3_Plus)
print(f'memories: {n}, {bad} differing bytes/readbacks')
sys.exit(bool(bad))

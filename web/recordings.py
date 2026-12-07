"""Online matches and explicitly chosen play sessions share performance data, not network ratings."""

NETWORK_FIELDS = {
    "rx_pps", "tx_pps", "max_rx_gap_ms", "max_tx_gap_ms", "stall", "stalls", "worst_ms",
    "rx_packets", "lost_packets", "loss_events", "loss_pct", "ping_ms", "ping_attempt", "ping_attempts",
    "ping_samples", "ping_sum_ms", "ping_estimated", "network_health_samples", "network_healthy_samples", "network_health_version",
    "spike", "spikes", "pc_freeze", "pc_freezes", "worst_spike_ms", "connection",
}


def is_play(row):
    return row.get("session_kind") == "play"


def clean(row):
    row["session_kind"] = "play" if is_play(row) else "match"
    if is_play(row):
        for key in NETWORK_FIELDS:
            row.pop(key, None)
        for key in ("region", "region_provider", "region_code"):
            row[key] = ""
    return row

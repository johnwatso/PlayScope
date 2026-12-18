"""Synthetic evidence for scripts/preview-dashboard.py. Never used by the production server."""


def seed(matches, benchmarks, iso, start, play):
    matches.clear()
    benchmarks.clear()
    for voltage, memory, fps, watts, count in [
        (0, 2500, 184, 304, 5),
        (-30, 2500, 188, 296, 4),
        (-50, 2500, 192, 283, 5),
        (-80, 2500, 181, 277, 4),
        (-70, 2750, 180, 280, 1),
        (-70, 2714, 197, 278, 5),
    ]:
        for i in range(count):
            play(start, "Desk", "The Finals", False, False)
            m = matches[-1]
            n = int(m["minutes"] * 60)
            rate, power = fps + i - 2, watts + i - 2
            m.update(
                gpu_driver="26.11.1",
                game_version="8.1.2",
                tuning_status="available",
                tuning_factory=str(voltage == 0).lower(),
                tuning_gpu=m["gpu"],
                tuning_device_id="7550",
                tuning_voltage_mv=voltage,
                tuning_default_voltage_mv=0,
                tuning_vram_max_mhz=memory,
                tuning_default_vram_max_mhz=2500,
                tuning_memory_timing="default",
                tuning_power_limit_pct=0,
                tuning_default_power_limit_pct=0,
                tuning_checks=12,
                gpu_load_avg=98,
                fps_avg=rate,
                fps_1pct_low=rate * 0.715,
                gpu_power_avg=power,
                gpu_temp_avg=power / 5,
                frame_sd_ms=1.7 + i * 0.02,
                aligned_seconds=n,
                aligned_watts_sum=n * power,
                aligned_fps_sum=n * rate,
                profile="Stock" if voltage == 0 else "UV",
                pm_frames=n * rate,
            )
            start += 3600
        benchmarks.append(
            dict(
                {k: v for k, v in m.items() if k.startswith("tuning_")},
                _time=iso(start - 1800),
                pc="Desk",
                test="Steel Nomad",
                attribution="Observed",
                gpu_power_avg=power,
                gpu_temp_avg=power / 5,
                cpu=m.get("cpu", ""),
                score=rate * 36,
                gpu=m["gpu"],
                gpu_driver=m["gpu_driver"],
                benchmark_version="2.32",
            )
        )
    play(start - 9000, "Living room", "Apex Legends", False, False)
    matches[-1].update(
        tuning_status="available",
        tuning_power_limit_pct=0,
        tuning_default_power_limit_pct=0,
        tuning_power_limit_mw=200000,
        tuning_default_power_limit_mw=200000,
        game_version="5.3",
    )
    matches.sort(key=lambda r: r["_time"])

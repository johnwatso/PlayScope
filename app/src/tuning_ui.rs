// Included by ui.rs so the native preview exercises exactly the installed layout.
pub const TUNE_NOTICES: [&str; 7] = [
    "Offer tuning assistance",
    "Benchmark completion",
    "Settings applied",
    "Retest required",
    "Session completed",
    "Instability observed",
    "Recovery required",
];
pub const GOALS: [&str; 7] = [
    "Balanced",
    "Maximum performance",
    "Undervolting",
    "Maximum efficiency",
    "Cooler and quieter",
    "Stability validation",
    "Frame consistency",
];
fn assistant_xml(bold: &str) -> String {
    let preferences = TUNE_NOTICES
        .iter()
        .enumerate()
        .map(|(i, t)| {
            setting(
                t,
                "",
                &format!(r#"<Checkbox Style="Switch" Name="t.pref{i}" Slot.VAlign="Center"/>"#),
            )
        })
        .collect::<String>();
    let metrics = ["Baseline", "Latest", "Best observed"]
        .iter()
        .enumerate()
        .map(|(i, t)| {
            format!(
                r#"
      <VBox Slot.Fill="1" Spacing="3"><Label Text="{t}" TextSize="12" Class="muted"/>
      <Label Name="t.score{i}" Text="–" TextSize="23" {bold}/></VBox>"#
            )
        })
        .collect::<String>();
    let goals = GOALS.join("|");
    format!(
        r#"<ScrollBox Name="page.tuning"><VBox Slot.Padding="26,20,26,24" Spacing="14">
      <HBox Spacing="10"><Label Text="Tuning Assistant" TextSize="26" {bold} Slot.Fill="1" Slot.VAlign="Center"/>
      <Button Text="Read settings" OnClicked="t.refresh"/></HBox>
      <VBox Spacing="4"><Label Name="t.gpu" Text="Reading graphics card…" TextSize="15" {bold} Wrap="true"/>
      <Label Name="t.settings" Text="" TextSize="13" Class="muted" Wrap="true"/></VBox>
      <Border Class="card" Padding="16,14" CornerRadius="8"><VBox Spacing="10">
        <Label Name="t.stage" Text="Manual tuning" TextSize="16" {bold} Wrap="true"/>
        <Label Name="t.next" Text="Run a benchmark in 3DMark, then return here." TextSize="14" Wrap="true"/>
        <HBox Name="t.setup" Spacing="10">
          <ComboBox Name="t.goal" Items="{goals}" Selected="0" Slot.Fill="1"/>
          <ComboBox Name="t.loss" Items="0% loss|1% loss|2% loss|3% loss|4% loss|5% loss" Selected="2" Width="110" Tooltip="Maximum acceptable score loss"/>
          <Button Name="t.start" Text="Start tuning" OnClicked="t.start" Style="Primary"/>
        </HBox>
        <ComboBox Name="t.base" Items="Current settings|Factory settings (observed)" Selected="0"/>
        <HBox Name="t.active" Spacing="8" Visibility="Collapsed"><Button Name="t.pause" Text="Pause" OnClicked="t.pause"/>
          <Button Text="Stop" OnClicked="t.stop"/><Spacer Slot.Fill="1"/><Button Text="Finish and review" OnClicked="t.finish" Style="Primary"/></HBox>
        <Label Name="t.message" Text="" Class="muted" TextSize="12" Wrap="true"/>
      </VBox></Border>
      <Border Class="card" Padding="16,14" CornerRadius="8"><VBox Spacing="7">
        <Label Name="t.test" Text="Benchmark progress" TextSize="15" {bold} Wrap="true"/>
        <HBox Spacing="12">{metrics}</HBox>
        <Plot Name="t.plot" Height="82" Legend="Hidden"/>
        <Label Name="t.delta" Text="" Class="muted" TextSize="13" Wrap="true"/>
        <Label Name="t.review" Text="" TextSize="13" Wrap="true"/>
        <Label Name="t.validation" Text="" TextSize="13" Wrap="true"/>
      </VBox></Border>
      <HBox Spacing="8"><Button Text="Save profile" OnClicked="t.profile"/><Button Text="Export results" OnClicked="t.export"/>
         <Spacer Slot.Fill="1"/><Button Name="t.run" Text="Run Time Spy" OnClicked="t.run" Visibility="Collapsed"/></HBox>
      <VBox Name="t.enterprise" Spacing="6" Visibility="Collapsed">
         <Label Text="Enterprise · Up to 3 Time Spy tests in 30 min at unchanged settings. Stop prevents the next launch. Cancel a running test in 3DMark." TextSize="13" Wrap="true"/>
         <HBox Spacing="8"><Button Text="Run 3 tests" OnClicked="t.repeat"/><Button Text="Stop after this test" OnClicked="t.cancel"/></HBox>
      </VBox>
      <Label Text="Hardware controls" {bold} TextSize="17"/>
      <Label Text="Manual mode · Make changes in your tuning utility. Assisted and Automatic require verified controls and rollback for this GPU and driver." Class="muted" TextSize="13" Wrap="true"/>
      <Label Name="t.caps" Text="" TextSize="13" Wrap="true"/>
      <Label Text="Benchmark and incident history" TextSize="17" {bold}/>
      <ListView Name="t.history" Height="156"/>
      <Label Text="Practice with a simulated GPU" TextSize="17" {bold}/>
      <Label Text="Simulated RX 9070 XT · Efficiency · Voltage offset −70 to 0 mV. Up to 8 trials or 5 min. Stop at 85 °C, 330 W, sensor loss, regression or diminishing returns. Restore the simulated original on completion. No physical changes." TextSize="13" Class="muted" Wrap="true"/>
      <HBox Spacing="8"><Button Text="Start assisted demo" OnClicked="t.assist"/><Button Text="Authorise automatic demo" OnClicked="t.auto"/></HBox>
      <Label Name="t.lab" Text="Simulation idle" TextSize="14" Wrap="true"/>
      <HBox Spacing="8"><Button Text="Apply simulated step" OnClicked="t.step"/><Button Text="Pause / resume" OnClicked="t.hold"/><Button Text="Stop / reset" OnClicked="t.reset"/></HBox>
      <Label Text="Invitations" TextSize="17" {bold}/>
      <HBox Spacing="10"><Button Text="Maybe later" OnClicked="t.later"/><Button Text="Don't ask again" OnClicked="t.never"/></HBox>
      {preferences}
      <Button Text="Save notification preferences" OnClicked="t.prefs" Slot.HAlign="Right"/>
    </VBox></ScrollBox>"#
    )
}

pub fn tuning_plot(w: Rid, values: &[f64]) {
    unsafe {
        let plot = widget_find(w, "t.plot");
        show(plot, !values.is_empty());
        if values.is_empty() {
            return;
        }
        Rplot_clear(plot);
        let s = Rplot_add_series(plot, cstr("Score").as_ptr());
        Rplot_set_series_marker(plot, s, R_PLOT_MARKER_CIRCLE, 4.5);
        Rplot_set_series_line(plot, s, R_PLOT_LINE_NONE, 0.);
        let x: Vec<f64> = (1..=values.len()).map(|i| i as f64).collect();
        Rplot_set_series_data(plot, s, x.as_ptr(), values.as_ptr(), x.len() as i32);
        Rplot_set_axis_range(plot, R_PLOT_X, 0.5, values.len() as f64 + 0.5);
        let low = values.iter().copied().reduce(f64::min).unwrap();
        let high = values.iter().copied().reduce(f64::max).unwrap();
        Rplot_set_axis_range(plot, R_PLOT_Y, low * 0.995, high * 1.005);
        Rplot_set_axis_format(plot, R_PLOT_Y, cstr("%.0f").as_ptr());
    }
}

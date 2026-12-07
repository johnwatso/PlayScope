// Only the parts of ECharts the dashboard draws with. scripts/build-echarts.sh turns this into web/static/echarts.min.js.
import * as echarts from "echarts/core";
import { LineChart, BarChart } from "echarts/charts";
import { GridComponent, TooltipComponent, LegendComponent, LegendScrollComponent, DataZoomSliderComponent, ToolboxComponent, MarkLineComponent } from "echarts/components";
import { CanvasRenderer } from "echarts/renderers";

echarts.use([LineChart, BarChart, GridComponent, TooltipComponent, LegendComponent, LegendScrollComponent, DataZoomSliderComponent, ToolboxComponent, MarkLineComponent, CanvasRenderer]);
globalThis.echarts = echarts;

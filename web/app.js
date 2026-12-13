"use strict";

const byId = id => document.getElementById(id);
const file = byId("file");
const send = byId("send");
const sheet = byId("sheet");
const download = byId("download");
const downloadAll = byId("download-all");
const jobs = byId("jobs");
const maxFiles = 10;
const maxMB = 5; // Match DefaultBodyLimit in hpfn-server.rs.
const sizeError = `Tệp vượt quá ${maxMB} MB. Hãy chọn tệp nhỏ hơn.`;
const pickerHint = `Tối đa ${maxFiles} tệp, mỗi tệp tối đa ${maxMB} MB`;
let selectedJob;
const phaseNames = {
  parse: "Đọc dữ liệu",
  shelf: "Xếp ban đầu",
  cells: "Tối ưu cụm",
  race: "Tối ưu toàn tấm",
  validate: "Kiểm tra kết quả",
  done: "Hoàn tất",
  failed: "Thất bại",
};

function phase(state, label, target = byId("phase")) {
  target.dataset.state = state;
  target.textContent = label;
}

function showTime(ms, target = byId("elapsed")) {
  target.textContent = (ms / 1000).toFixed(1).replace(".", ",") + " s";
}

function reset() {
  download.removeAttribute("href");
  download.hidden = true;
  byId("validation").hidden = true;
  byId("dimensions").hidden = true;
  byId("empty").hidden = false;
  sheet.setAttribute("hidden", "");
  sheet.replaceChildren();
  byId("count").textContent = "- / -";
  byId("time-label").textContent = "Thời gian";
  showTime(0);
}

byId("filename").textContent = pickerHint;
file.addEventListener("change", () => {
  const files = Array.from(file.files);
  const count = files.length;
  const error = byId("error");
  error.textContent = count > maxFiles ? `Mỗi lần chỉ gửi tối đa ${maxFiles} tệp.`
    : files.some(input => !/\.json$/i.test(input.name)) ? "Hãy chọn các tệp có đuôi .json." : "";
  error.hidden = !error.textContent;
  send.disabled = !count || !error.hidden;
  byId("filename").textContent = count > 1 ? `Đã chọn ${count} tệp` : files[0]?.name ?? pickerHint;
  if (selectedJob) return;
  phase("idle", send.disabled ? "Chờ tệp" : "Sẵn sàng");
  byId("message").textContent = send.disabled ? "Chọn tệp JSON để bắt đầu." : "Nhấn Gửi để xếp các mảnh rập.";
});

function draw({ L, W, pieces }, { placements }) {
  const radii = new Map(pieces.map(piece => [piece.id, piece.radius]));
  sheet.setAttribute("viewBox", `0 0 ${L} ${W}`);
  const group = document.createElementNS(sheet.namespaceURI, "g");
  group.setAttribute("transform", `translate(0 ${W}) scale(1 -1)`);
  for (const { set_id, piece_id, center, vertices } of placements) {
    const shape = document.createElementNS(sheet.namespaceURI, center ? "circle" : "polygon");
    if (center) {
      shape.setAttribute("cx", center[0]);
      shape.setAttribute("cy", center[1]);
      shape.setAttribute("r", radii.get(piece_id));
    } else {
      shape.setAttribute("points", vertices.join(" "));
    }
    const hue = (set_id * 137.508 + 30) % 360;
    shape.setAttribute("fill", `hsl(${hue} 58% 67%)`);
    shape.setAttribute("stroke", `hsl(${hue} 60% 31%)`);
    shape.setAttribute("stroke-width", "0.65");
    shape.setAttribute("vector-effect", "non-scaling-stroke");
    group.append(shape);
  }
  sheet.replaceChildren(group);
  sheet.removeAttribute("hidden");
  byId("empty").hidden = true;
  byId("size").textContent = `${L} × ${W} mm`;
  byId("dimensions").hidden = false;
}

function showReport(report) {
  const body = byId("metrics");
  body.replaceChildren();
  for (const [label, data] of [["Nghiêm ngặt", report.strict], ["Chấm thi", report.checker]]) {
    const row = body.insertRow();
    const title = document.createElement("th");
    title.scope = "row";
    title.textContent = label;
    row.append(title);
    for (const key of ["Nf", "Ne", "WA", "min_gap"]) {
      const value = data[key];
      const cell = row.insertCell();
      cell.textContent = value == null ? "-" : value.toLocaleString("vi-VN", {
        maximumFractionDigits: key === "WA" ? 2 : 6,
      });
      if (value != null) cell.title = String(value);
    }
  }
  byId("validation").hidden = false;
}

async function request(url, options) {
  const response = await fetch(url, { cache: "no-store", ...options });
  if (response.status === 413) throw new Error(sizeError);
  if (!response.ok) throw new Error(`Máy chủ trả về lỗi ${response.status}.`);
  return response;
}

function selectJob(job) {
  selectedJob?.row.removeAttribute("aria-current");
  selectedJob = job;
  job.row.setAttribute("aria-current", "true");
  reset();
  byId("selected-name").textContent = job.file.name;
  showJob(job);
}

function showJob(job) {
  const { state, label, elapsed, count, link } = job;
  phase(state, label);
  showTime(elapsed);
  byId("count").textContent = count;
  byId("message").textContent = state === "failed"
    ? "Kiểm tra tệp và kết nối rồi gửi lại." : "Sơ đồ sẽ hiện khi xếp xong.";
  if (state !== "done") return;
  draw(job.input, job.result);
  showReport(job.report);
  download.href = link.href;
  download.download = link.download;
  download.hidden = false;
  byId("time-label").textContent = "Tổng thời gian";
}

function update(job, state, label) {
  job.state = state;
  job.label = label;
  const cells = job.row.cells;
  phase(state, job.error ? `${label}. ${job.error}` : label, cells[1]);
  showTime(job.elapsed, cells[2]);
  cells[3].textContent = job.count;
  if (job === selectedJob) showJob(job);
}

function createJob(input) {
  const row = jobs.insertRow();
  row.tabIndex = 0;
  row.setAttribute("role", "button");
  for (const header of jobs.closest("table").tHead.rows[0].cells) {
    const cell = row.insertCell();
    cell.dataset.label = header.textContent;
    cell.textContent = "-";
  }
  row.cells[0].textContent = input.name;
  const job = { file: input, row, elapsed: 0, count: "- / -" };
  row.addEventListener("click", event => {
    if (event.target !== job.link) selectJob(job);
  });
  row.addEventListener("keydown", event => {
    if (event.target !== row || (event.key !== "Enter" && event.key !== " ")) return;
    event.preventDefault();
    selectJob(job);
  });
  update(job, "running", "Đang gửi");
  return job;
}

async function runJob(job) {
  const start = performance.now();
  try {
    if (job.file.size > maxMB * 1024 * 1024) throw new Error(sizeError);
    const { id } = await (await request("/jobs", { method: "POST", body: job.file })).json();
    const url = `/jobs/${encodeURIComponent(id)}`;
    while (true) {
      const status = await (await request(url)).json();
      job.elapsed = status.elapsed_ms;
      job.count = `${status.best_n} / ${status.n_max}`;
      if (status.state === "failed") throw new Error(status.error ?? "");
      if (status.state === "done") break;
      update(job, "running", phaseNames[status.phase] ?? "Đang xếp");
      await new Promise(resolve => setTimeout(resolve, 500));
    }

    update(job, "running", "Nhận kết quả");
    // Download the same bytes used for the preview, even after the job expires.
    const [output, report, input] = await Promise.all([
      request(url + "/result").then(response => response.blob()),
      request(url + "/report").then(response => response.json()),
      job.file.text().then(JSON.parse),
    ]);
    job.input = input;
    job.result = JSON.parse(await output.text());
    job.report = report;
    job.row.cells[4].textContent = report.strict.Ne ?? "-";
    const link = document.createElement("a");
    link.href = URL.createObjectURL(output);
    link.download = job.file.name.replace(/\.json$/i, "_placements.json");
    link.textContent = "Tải JSON";
    link.setAttribute("aria-label", `Tải ${link.download}`);
    job.link = link;
    job.row.cells[5].replaceChildren(link);
    downloadAll.disabled = false;
    job.elapsed = performance.now() - start;
    update(job, "done", phaseNames.done);
  } catch (error) {
    job.error = error instanceof TypeError ? "Không thể kết nối với máy chủ."
      : error instanceof SyntaxError ? "Dữ liệu JSON không hợp lệ."
      : error.message || "Không thể hoàn tất.";
    update(job, "failed", phaseNames.failed);
  }
}

downloadAll.addEventListener("click", () => {
  for (const link of jobs.querySelectorAll("a")) link.click();
});

byId("upload").addEventListener("submit", async event => {
  event.preventDefault();
  if (!file.files.length || send.disabled) return;
  file.disabled = send.disabled = true;
  // Each row owns its download until the next batch replaces the table.
  for (const link of jobs.querySelectorAll("a")) URL.revokeObjectURL(link.href);
  jobs.replaceChildren();
  downloadAll.disabled = true;
  byId("job-list").hidden = false;
  const batch = Array.from(file.files, createJob);
  selectJob(batch[0]);
  try {
    await Promise.all(batch.map(runJob));
  } finally {
    file.disabled = send.disabled = false;
  }
});

// Build with npm run build:lite first. This browser uses only memory-backed
// IPC fixtures and assets under .build/lite-dist. No system dialogs or projects.
import assert from "node:assert/strict";
import { mkdir } from "node:fs/promises";
import { chromium } from "playwright-core";

const origin = "http://lite.test";
const screenshots = process.argv.includes("--screenshots");
const assets = process.argv.includes("--isolated")
  ? ".build/lite-060-check/"
  : ".build/lite-dist/";
const day = "2026-11-30";
const pendingFile = "示例公司 · 美元账户.xlsx";
const localNumber = "001234560007";
const preview = [
  "示例银行    月度账户对账单",
  "账户名称    示例公司",
  "账户编号    001-234-560-007",
  "币种    USD",
  "结单日    2026-11-30",
  "摘要    发生额    账面余额",
  "期初余额        8,960.00",
  "利息收入    83.50    9,043.50",
  "收入合计    83.50    支出合计    0.00",
  "期末余额        9,043.50",
].join("\n");

function syntheticDesk() {
  const accounts = [
    {
      id: "A",
      account: "001234560001",
      bank: "ECOBANK",
      currency: "USD",
      note: "示例公司 · 结算户",
    },
    {
      id: "B",
      account: "001234560002",
      bank: "ECOBANK",
      currency: "GHS",
      note: "示例公司 · 本币户",
    },
    {
      id: "C",
      account: "001234560003",
      bank: "STANBIC",
      currency: "USD",
      note: "示例公司 · 备用金",
    },
    {
      id: "G",
      account: "001234560011",
      bank: "UBA",
      currency: "NGN",
      note: "运营账户",
    },
  ];
  for (const a of accounts)
    Object.assign(a, {
      company: ["C", "G"].includes(a.id) ? "" : "示例有限公司",
      short_name: ["C", "G"].includes(a.id) ? "" : "示例",
      closed: false,
      first_month: "2026-10",
      last_month: a.id === "G" ? "2026-10" : "2026-11",
      used: true,
      source: "自动识别",
    });
  const rules = [
    {
      id: "rule-A",
      account_id: "A",
      raw_account: accounts[0].account,
      bank: "ECOBANK",
      currency: "USD",
      format: "ecobank",
      format_name: "多账户对账单",
      hint: "",
    },
  ];
  const state = {
    root: "E:\\对账项目\\西非大区",
    rev: 1,
    receipts: [],
    pending: [],
    rows: [],
    accounts,
    rules,
    allow_missing_bank: false,
    month: "",
  };
  const examplePath = "E:\\对账项目\\管理中心";
  const home = {
    recent: [examplePath, "E:\\对账项目\\海外结算", "E:\\对账项目\\采购中心"],
    active: null,
  };
  let session = 0;
  function open(name) {
    home.active = {
      name,
      root: state.root,
      session: String(++session),
      months: [],
      last: "",
    };
    return home.active;
  }
  const calls = [];
  const row = (source, file, bank, account, balance, extra = {}) => ({
    id: source,
    account_issue: "",
    company: "",
    period: "2026-11",
    source,
    file,
    bank,
    raw_bank: bank,
    confirmed_month: "",
    account,
    balance,
    page: 1,
    end_page: 1,
    pages: 1,
    raw_account: account,
    currency: "USD",
    date: day,
    format: bank,
    format_name: "月度对账单",
    status: "auto",
    matched: "",
    hint: "",
    evidence: [],
    issues: [],
    suggested: [],
    candidates: [],
    conflict: "",
    ...extra,
  });
  const files = [
    [
      row(
        "one",
        "Ecobank · 账户汇总.pdf",
        "ECOBANK",
        accounts[0].account,
        "275130.20",
        { id: "1a", matched: "A", language: "en" },
      ),
      row(
        "one",
        "Ecobank · 账户汇总.pdf",
        "ECOBANK",
        accounts[1].account,
        "39640.00",
        { id: "1b", currency: "GHS", matched: "B", language: "en" },
      ),
    ],
    [
      row("two", pendingFile, "示例银行", "", "", {
        language: "zh",
        raw_account: "001-234-560-007",
        identifiers: ["000123456007"],
        format: "summary",
        account_issue: "账号不完整",
        company: "示例公司",
        suggested: ["A"],
        folder_hint: "示例分公司",
        format_name: "月度账户对账单",
        candidates: ["9043.50"],
        status: "pending",
        issues: ["请核实收款账号及期末余额"],
        proof: {
          route: "月度汇总表 → 期末余额标签",
          source_date: "2026-11-30",
          source_currency: "USD",
          source_issues: [],
          balance_basis: "取结单日对应的期末余额",
          identity: "账号有多种写法，请核对台账",
          opening: "8960.00",
          credit: "83.50",
          debit: "0.00",
          closing: "9043.50",
          computed: "9043.50",
          verification: "期初余额加收入、减支出，与识别期末一致。",
          reviewed: false,
        },
        evidence: [
          "账户编号  001-234-560-007",
          "结单日  2026-11-30",
          "期末余额  9,043.50",
        ],
      }),
    ],
    [
      row(
        "three",
        "Stanbic · 美元对账单.pdf",
        "STANBIC",
        accounts[2].account,
        "60502.15",
        { page: 2, end_page: 3, pages: 3, matched: "C" },
      ),
    ],
    [
      row("four", "运营账户 · 11月.pdf", "UBA", "001234560004", "0.00", {
        currency: "NGN",
      }),
    ],
    [
      row("five", "境外结算账户.pdf", "ZENITH", "001234560005", "-350.00", {
        status: "confirmed",
        language: "pt",
        ocr_profile: "latin",
      }),
    ],
    [
      row("six", "本币账户 · 月结单.pdf", "GCB", "001234560006", "9815.64", {
        language: "en",
        currency: "GHS",
        month_end: "月末已覆盖",
        daily: true,
        sequence: "31",
        opening: "9000.00",
        evidence: ["原文测试 <script>未执行</script>"],
      }),
    ],
    [
      row("prior", "示例日结单.htm", "GCB", "001234560006", "9000.00", {
        language: "sr",
        currency: "GHS",
        daily: true,
        sequence: "30",
        opening: "7200.20",
        date: "2026-11-29",
        status: "history",
        month_end: "历史日结",
      }),
    ],
  ];
  let scope;
  function snapshot() {
    state.receipts = state.month
      ? accounts.map((a) => ({
          account_id: a.id,
          expected: scope ? scope.includes(a.id) : !a.closed,
          received: state.rows.some(
            (r) => r.matched === a.id && r.status !== "excluded",
          ),
          pending: false,
          reason: "",
          month_end: a.id === "A" ? "月末已覆盖" : "月末待核实",
        }))
      : [];
    state.pending = state.rows.filter((r) => r.account_issue);
    return state;
  }
  function change(p) {
    if (p.action === "settings") {
      state.allow_missing_bank = p.allow_missing_bank;
    } else if (p.action === "scope") {
      scope = p.ids;
    } else if (p.action === "company") {
      for (const a of accounts)
        if (p.ids.includes(a.id))
          Object.assign(a, { company: p.company, short_name: p.short_name });
    } else if (p.action === "move") {
      assert.equal(p.month, "2026-10");
      assert.equal(p.source, "one");
      state.rows = state.rows.filter((r) => r.source !== p.source);
    } else if (p.action === "review") {
      const target = state.rows.find((r) => r.id === p.id);
      assert(target);
      if (target.status === "confirmed") {
        assert.equal(p.remember, false);
        assert.equal(p.account_id, "D");
        state.rev++;
        return snapshot();
      }
      assert.equal(p.remember, true);
      assert.equal(p.account_id, "");
      assert.equal(p.account, localNumber);
      assert.equal(p.balance, "9043.50");
      assert.equal(p.bank, "示例银行西区");
      assert.equal(p.date, "2026-10-31");
      assert.equal(p.confirm_period, true);
      assert.equal(p.confirm_end, false);
      assert.equal(p.labels.balance, "期末余额");
      assert.equal(p.apply_similar, true);
      Object.assign(target, {
        account: p.account,
        balance: p.balance,
        date: p.date,
        bank: p.bank,
        confirmed_month: state.month,
        status: "confirmed",
        matched: "D",
        proof: {
          ...target.proof,
          source_issues: [...target.issues],
          reviewed: true,
          identity: "人工确认台账账户",
        },
        account_issue: "",
        issues: [],
      });
      accounts.push({
        id: "D",
        company: "示例公司",
        short_name: "西区",
        closed: false,
        source: "自动识别",
        first_month: "2026-11",
        last_month: "2026-11",
        account: p.account,
        bank: p.bank,
        currency: p.currency,
        note: "",
      });
      rules.push({
        id: "rule-D",
        account_id: "D",
        bank: p.bank,
        currency: p.currency,
        format: target.format,
        format_name: target.format_name,
        raw_account: target.raw_account,
        hint: "",
        labels: p.labels,
      });
    } else if (p.action === "account") {
      if (p.id) {
        assert.equal(p.id, "A");
        assert.equal(p.bank, "Ecobank Ghana Limited");
        Object.assign(
          accounts.find((a) => a.id === "A"),
          p,
        );
      } else {
        assert.equal(p.currency, "EUR");
        assert.equal(p.account, "000123456008");
        assert.deepEqual(p.aliases, ["DE12 3456 7801", "00004567"]);
        accounts.push({ ...p, id: "E", source: "手工新增" });
      }
    } else if (p.action === "forget") {
      assert.equal(p.id, "rule-D");
      rules.splice(
        rules.findIndex((r) => r.id === p.id),
        1,
      );
    } else if (p.action === "clear") {
      state.rows = [];
    } else if (p.action === "exclude" || p.action === "restore") {
      const target = state.rows.find((r) => r.id === p.id);
      assert.equal(target.id, "four");
      target.status = p.action === "exclude" ? "excluded" : "auto";
    } else throw Error("Unexpected lite_action " + p.action);
    state.rev++;
    return snapshot();
  }
  function invoke(cmd, args = {}) {
    calls.push({ cmd, ...args });
    if (cmd === "lite_home") return home;
    if (cmd === "lite_project") {
      assert.equal(args.session, null);
      if (args.mode === "open") return null; // cancelled
      if (args.mode === "recent") assert.equal(args.path, examplePath);
      if (args.mode === "create") assert.equal(args.name, "西非大区");
      return open(args.name || "管理中心");
    }
    assert.equal(args.session, home.active.session, cmd);
    if (cmd === "lite_close") {
      home.active = null;
      return;
    }
    if (cmd === "lite_month") {
      if (!home.active.months.includes(args.month))
        home.active.months.push(args.month);
      state.month = home.active.last = args.month;
      return home.active;
    }
    if (cmd === "lite_backup") return "示例资料/项目备份/对账单.db";
    assert.equal(args.month, home.active.last, cmd);
    if (cmd === "lite_snapshot") return snapshot();
    if (cmd === "lite_pick") {
      if (args.mode === "scan") return [];
      if (args.mode === "files")
        return [{ token: "duplicate", file: files[0][0].file }];
      assert.equal(args.mode, "folder");
      return [
        ...files.map(([r]) => ({ file: r.file, token: r.source })),
        { file: "说明.zip", token: "", skip: "请解压后导入" },
      ];
    }
    if (cmd === "lite_read") {
      if (args.token === "duplicate")
        return { added: 0, message: "已跳过重复原件" };
      const entries = files.find(([r]) => r.source === args.token);
      assert(entries);
      state.rows.push(...entries);
      state.rev++;
      return { added: entries.length, message: "", source: args.token };
    }
    if (cmd === "lite_preview") {
      if (args.source === "five")
        return { text: "Saldo final  -350,00", image: "" };
      if (args.source === "prior")
        return { text: "日结单 <script>未执行</script>", image: "" };
      if (args.source === "six")
        return {
          text: "余额 9815.64",
          image:
            "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw==",
        };
      assert.equal(args.source, "two");
      assert.equal(args.page, 1);
      return { text: preview, image: "" };
    }
    if (cmd === "lite_open") {
      assert(["folder", "export", "root", "input"].includes(args.kind));
      return null;
    }
    assert.equal(args.rev, state.rev, "stale task revision in " + cmd);
    if (cmd === "lite_reparse") {
      assert.equal(args.source, "one");
      assert(["auto", "cyrillic"].includes(args.ocrProfile));
      state.rev++;
      return snapshot();
    }
    if (cmd === "lite_action") return change(args.payload);
    if (cmd === "lite_register_preview") {
      const account = {
        ...accounts[0],
        id: "",
        account: "000123456099",
        source: "Excel 导入",
        company: "远洋有限公司",
        short_name: "远洋",
      };
      const file = args.kind === "excel" ? "银行台账.xlsx" : "历史对账单";
      return {
        token: "x",
        file,
        lines: [
          { line: 2, kind: "new", reason: "", account, current: null },
          {
            line: 3,
            kind: "conflict",
            reason: "单位不一致",
            account: { ...accounts[0], company: "其他单位" },
            current: accounts[0],
          },
          {
            line: 4,
            kind: "invalid",
            reason: "账号非文本",
            account,
            current: null,
          },
        ],
      };
    }
    if (cmd === "lite_register_commit") {
      assert.equal(args.token, "x");
      assert.deepEqual(args.lines, [2]);
      accounts.push({
        ...accounts[0],
        id: "F",
        account: "000123456099",
        source: "Excel 导入",
        company: "远洋有限公司",
        short_name: "远洋",
      });
      state.rev++;
      return snapshot();
    }
    if (cmd === "lite_export") {
      if (["ledger", "checklist", "template"].includes(args.kind)) {
        assert.equal(args.partial, false);
        return { path: "示例资料/账户台账.xlsx", count: accounts.length };
      }
      assert(["standard", "details"].includes(args.kind));
      assert.equal(
        args.partial,
        state.rows.some((r) => r.status === "pending"),
      );
      return {
        path: "示例资料/银行对账单.xlsx",
        count: state.rows.filter((r) =>
          ["auto", "confirmed"].includes(r.status),
        ).length,
      };
    }
    throw Error("Unexpected IPC command " + cmd);
  }
  return { invoke, calls, state, home };
}

const browser = await chromium.launch({ channel: "msedge", headless: true });
try {
  const page = await browser.newPage({
    viewport: { width: 1366, height: 820 },
    locale: "zh-CN",
  });
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.setDefaultTimeout(9000);
  await page.route("**/*", async (route) => {
    const url = new URL(route.request().url());
    const file = url.pathname === "/" ? "index.html" : url.pathname.slice(1);
    if (url.origin !== origin || !/^(index\.html|assets\/[\w.-]+)$/.test(file))
      return route.abort();
    await route.fulfill({ path: assets + file });
  });
  const { invoke, calls, state, home } = syntheticDesk();
  await page.exposeFunction("mockLite", (...args) => {
    try {
      return invoke(...args);
    } catch (e) {
      errors.push(e.message);
      throw e;
    }
  });
  await page.addInitScript(() => {
    // Keep the real JS Channel and simulate the native ordered event stream.
    let next = 1;
    const channels = new Map();
    const pending = new Map();
    const skipped = [];
    const now = performance.now.bind(performance);
    let offset = 0;
    performance.now = () => now() + offset;
    const send = (id, message) => {
      const ch = channels.get(id);
      if (!ch) throw Error("Unknown or closed channel " + id);
      ch.callback({
        index: ch.index++,
        ...(message ? { message } : { end: true }),
      });
    };
    window.__TAURI_INTERNALS__ = {
      transformCallback(callback) {
        const id = next++;
        channels.set(id, { callback, index: 0 });
        return id;
      },
      unregisterCallback(id) {
        channels.delete(id);
      },
      async invoke(cmd, args) {
        if (cmd === "lite_pick" && window.testQueue) {
          const queue = window.testQueue;
          delete window.testQueue;
          return queue;
        }
        if (cmd === "lite_skip") {
          const job = pending.get(args.token);
          if (!job || job.session !== args.session || job.month !== args.month)
            throw Error("Wrong file or month");
          skipped.push(args.token);
          return new Promise((finish) => {
            job.skip = finish;
          });
        }
        if (cmd !== "lite_read") return window.mockLite(cmd, args);
        const wire = args.onProgress.toJSON();
        if (wire !== "__CHANNEL__:" + args.onProgress.id)
          throw Error("Missing onProgress");
        if (args.token.startsWith("scan-")) {
          return new Promise((finish) => {
            pending.set(args.token, {
              ...args,
              id: args.onProgress.id,
              finish,
            });
            send(args.onProgress.id, { stage: "reading", page: 0, total: 0 });
          });
        }
        try {
          return await window.mockLite(cmd, { ...args, onProgress: wire });
        } finally {
          send(args.onProgress.id);
        }
      },
    };
    window.mockProgress = {
      skipped,
      emit(token, stage, page, total, advanceMs = 0) {
        offset += advanceMs;
        send(pending.get(token).id, { stage, page, total });
      },
      accept(token, accepted) {
        pending.get(token).skip(accepted);
      },
      finish(token, message) {
        pending.get(token).finish({ added: 0, source: "", message });
      },
      close(token) {
        send(pending.get(token).id);
        pending.delete(token);
      },
      count() {
        return channels.size;
      },
    };
  });
  if (screenshots) await mkdir(".build", { recursive: true });
  const capture = async (name) => {
    if (!screenshots) return;
    await page.mouse.move(3, 3);
    await page
      .locator(".ant-message-notice:visible")
      .first()
      .waitFor({ state: "hidden" });
    await page.screenshot({
      path: ".build/lite-060-" + name + ".png",
      animations: "disabled",
    });
  };
  // Ant Design may insert a space in buttons with two Han characters.
  const button = (label, scope = page) =>
    scope.getByRole("button", {
      name:
        typeof label === "string"
          ? new RegExp("^" + label.split("").join("\\s*") + "$")
          : label,
    });
  const click = (label, scope) => button(label, scope).click();
  const dialog = page.getByRole("dialog");
  const noDialog = () => dialog.first().waitFor({ state: "hidden" });
  const proof = dialog.locator(".recognition-details");
  const proofToggle = proof.locator("summary");
  const proofBody = proof.locator(".proof-body");
  const openProof = async () => {
    await proofToggle.getByText("识别依据").waitFor();
    assert(await proofBody.isHidden());
    await proofToggle.click();
    await proofBody.waitFor();
    assert(await proof.evaluate((e) => e.scrollWidth <= e.clientWidth + 1));
  };
  const table = page.getByRole("table", { name: "对账单记录" });
  const filter = (name) =>
    click(
      new RegExp("^" + name),
      page.getByRole("group", { name: "按状态筛选" }),
    );
  const field = (name, scope = page) => scope.getByLabel(name, { exact: true });
  const records = table.locator("tbody tr");
  const expectRows = async (n) => {
    if (n) await records.nth(n - 1).waitFor();
    await records.nth(n).waitFor({ state: "detached" });
    assert.equal(await records.count(), n);
  };
  const callsFor = (cmd) => calls.filter((c) => c.cmd === cmd);
  await page.goto(origin);
  const menu = (label) => page.getByRole("menuitem", { name: label }).click();
  const closeProject = async () => {
    await click(/^项目菜单/);
    await menu("关闭并切换项目");
    await button("打开项目").waitFor();
  };
  await button("新建项目").waitFor();
  await page.getByText("v0.6.0", { exact: true }).waitFor();
  assert.equal(await page.getByRole("button").count(), 2 + home.recent.length);
  assert.deepEqual(
    calls.map(({ cmd }) => cmd),
    ["lite_home"],
  );
  await capture("home");
  await click("打开项目"); // cancel the native dialog
  await click(/^管理中心/);
  await closeProject();
  home.recent = [];
  await page.reload();
  await button("新建项目").waitFor();
  await button("打开项目").waitFor();
  assert.equal(await page.getByRole("button").count(), 2);
  assert.equal(await page.getByText("最近项目").count(), 0);
  await capture("first-run");
  await click("新建项目");
  assert(await button("选择位置并创建", dialog).isDisabled());
  await field("项目名称", dialog).fill("西非大区");
  await click("选择位置并创建", dialog);
  await noDialog();
  await page.getByRole("heading", { name: "创建第一个月份" }).waitFor();
  assert.equal(callsFor("lite_month").length, 0);
  await click("账户台账");
  await field("搜索账户", dialog).click();
  await page.keyboard.press("Escape");
  await noDialog();
  await click("新建月份");
  await field("对账单所属月份", dialog).fill("2026-10");
  await click("创建月份", dialog);
  await noDialog();
  await click("2026年10月");
  await menu("新建月份");
  await field("对账单所属月份", dialog).fill("2026-11");
  await click("创建月份", dialog);
  await noDialog();
  await click("2026年11月");
  await menu("2026年10月");
  await click("2026年10月");
  await menu("2026年11月");
  await button("2026年11月").waitFor();
  await click(/^项目菜单/);
  await menu("备份项目数据库");
  await dialog.getByText("示例资料/项目备份/对账单.db").waitFor();
  await click("完成", dialog);
  await noDialog();
  for (const allow of [true, false]) {
    await click("项目设置");
    const toggle = dialog.getByRole("switch");
    await toggle.waitFor();
    assert.equal(await toggle.getAttribute("aria-checked"), String(!allow));
    await toggle.click();
    await click("保存设置", dialog);
    await noDialog();
    assert.equal(state.allow_missing_bank, allow);
  }
  const empty = page.getByRole("heading", { name: "导入银行对账单" });
  await empty.waitFor();
  await capture("empty");
  await click("打开当月原件目录");
  await click("扫描新增");
  await click("导入文件夹");
  await expectRows(7);
  await dialog.getByText("请解压后导入").waitFor();
  await capture("results");
  await click(/^已跳过/, dialog);
  await dialog.getByText("说明.zip").waitFor();
  assert.equal(await dialog.locator(".note-list > div").count(), 1);
  await click("完成", dialog);
  await noDialog();
  await click("上次导入结果");
  await field("搜索导入结果", dialog).fill("葡萄牙语");
  await dialog.getByText(/葡萄牙语 · 拉丁字母 OCR/).waitFor();
  assert.equal(await dialog.locator(".note-list > div").count(), 1);
  await field("搜索导入结果", dialog).fill("账户汇总");
  await dialog.getByText(/英语 · PDF 文字层/).waitFor();
  await dialog.getByText("新增 2 条").waitFor();
  await click("完成", dialog);
  await noDialog();
  assert.equal(callsFor("lite_read").length, 7);
  // File progress, ETA, skipping, stop-after-file and late events.
  await page.evaluate(() => {
    window.testQueue = [
      { token: "scan-a", file: "示例银行 · 十一月对账单.pdf" },
      { token: "scan-b", file: "第二份电子对账单.xlsx" },
      { token: "scan-c", file: "暂不处理.pdf" },
    ];
  });
  await click("选择文件");
  const skipCurrent = button(/跳过当前文件$/, dialog);
  await dialog.getByText("示例银行 · 十一月对账单.pdf").waitFor();
  await dialog.getByText("正在读取文件").waitFor();
  assert(await skipCurrent.isEnabled());
  await page.evaluate(() => {
    window.mockProgress.emit("scan-a", "reading", 1, 20);
    window.mockProgress.emit("scan-a", "ocr", 1, 20);
  });
  await dialog.getByText("正在识别第 1 / 20 页").waitFor();
  await dialog.getByText("估算中", { exact: true }).waitFor();
  await page.evaluate(() => {
    const emit = window.mockProgress.emit;
    for (let i = 2; i <= 8; i++) {
      emit("scan-a", "reading", i, 20, 14000);
      emit("scan-a", "ocr", i, 20, 1000);
    }
  });
  await dialog.getByText("正在识别第 8 / 20 页").waitFor();
  await dialog.getByText("约 3 分钟").waitFor();
  await dialog.getByText(/本文件已用\s+01:/).waitFor();
  await capture("progress");
  await skipCurrent.click();
  await dialog.getByText("正在跳过当前文件").waitFor();
  assert(await skipCurrent.isDisabled());
  await page.evaluate(() =>
    window.mockProgress.finish("scan-a", "已手动跳过，可重新导入"),
  );
  await dialog.getByText("第二份电子对账单.xlsx").waitFor();
  await dialog.getByText(/已处理 1 \/ 3 份/).waitFor();
  await page.evaluate(() => {
    const mock = window.mockProgress;
    // Late page and skip response from the preceding file.
    mock.emit("scan-a", "ocr", 9, 20);
    mock.accept("scan-a", true);
    mock.close("scan-a");
  });
  await dialog.getByText("正在读取文件").waitFor();
  assert(await skipCurrent.isEnabled());
  assert.equal(await dialog.getByText(/第 9 \/ 20/).count(), 0);
  await click("停止后续导入", dialog);
  await dialog.getByText("完成当前文件后停止").waitFor();
  await page.evaluate(() => window.mockProgress.emit("scan-b", "saving", 0, 0));
  await dialog.getByText("正在保存结果").waitFor();
  assert(await skipCurrent.isDisabled());
  await page.evaluate(() => {
    window.mockProgress.finish("scan-b", "已跳过重复原件");
    window.mockProgress.close("scan-b");
  });
  await dialog.getByText("已停止导入", { exact: true }).waitFor();
  await dialog.getByText(/已处理 2 \/ 3 份文件，新增 0 条记录/).waitFor();
  await dialog.getByText("已手动跳过，可重新导入").waitFor();
  await dialog.getByText("暂不处理.pdf").waitFor();
  await click("完成", dialog);
  await noDialog();
  await expectRows(7);
  assert.deepEqual(await page.evaluate(() => window.mockProgress.skipped), [
    "scan-a",
  ]);
  assert.equal(await page.evaluate(() => window.mockProgress.count()), 0);

  // A late skip racing with the storage boundary cannot report a false skip.
  await page.evaluate(() => {
    window.testQueue = [{ token: "scan-d", file: "正在归档.pdf" }];
  });
  await click("选择文件");
  await dialog.getByText("正在读取文件").waitFor();
  assert(await button("停止后续导入", dialog).isDisabled());
  await skipCurrent.click();
  await page.evaluate(() => window.mockProgress.accept("scan-d", false));
  await dialog.getByText("正在保存结果").waitFor();
  assert(await skipCurrent.isDisabled());
  await page.evaluate(() => {
    window.mockProgress.finish("scan-d", "本次已有此原件");
    window.mockProgress.close("scan-d");
  });
  await dialog.getByText("本次已有此原件").waitFor();
  await click("完成", dialog);
  await noDialog();
  assert.equal(await page.evaluate(() => window.mockProgress.count()), 0);

  await filter("历史日结");
  await expectRows(1);
  assert.equal(
    await records.first().evaluate((row) => getComputedStyle(row).display),
    "table-row",
  );
  await click("查看", records.first());
  await dialog.locator(".preview").getByText("塞尔维亚语 · 网页原文").waitFor();
  await field("原件内容", dialog)
    .getByText("日结单 <script>未执行</script>")
    .waitFor();
  assert.equal(await field("原件内容", dialog).locator("script").count(), 0);
  assert(await field("余额", dialog).isDisabled());
  // Older rows only contain daily opening and saved values. They have no
  // evidence payload. Do not misrepresent either value as a verified closing.
  await openProof();
  await proofBody.getByText("未保存原文片段，请查看原件。").waitFor();
  await proofBody.getByText("未提供，请对照原件核实。").waitFor();
  assert.deepEqual(await proof.locator(".proof-amounts dd").allTextContents(), [
    "7,200.20",
    "未提供",
    "未提供",
    "未提供",
    "未提供",
    "9,000.00",
  ]);
  await proofToggle.click();
  await dialog.getByText(/本月同账号日结明细/).click();
  await capture("history");
  await click(/^2026-11-30/, dialog);
  await dialog.locator(".preview").getByText("英语 · PDF 文字层").waitFor();
  await field("原件内容", dialog).locator("img").waitFor();
  assert.equal(await field("余额", dialog).inputValue(), "9815.64");
  await openProof();
  await proofBody.getByText("原文测试 <script>未执行</script>").waitFor();
  assert.equal(await proofBody.locator("script").count(), 0);
  await dialog.locator(".ant-modal-close").click();
  await noDialog();
  await filter("全部");
  await expectRows(7);
  assert.deepEqual(
    (await table.locator("thead th").allTextContents()).slice(0, 4),
    ["开户行 / 开户单位", "账号 / 币种", "余额", "日期"],
  );
  assert.equal(
    await records.filter({ hasText: "Ecobank · 账户汇总.pdf" }).count(),
    2,
  );
  await table.getByText("275,130.20", { exact: true }).waitFor();
  const secondAccount = records.filter({ hasText: "001234560002" });
  await secondAccount.getByText("示例有限公司", { exact: true }).waitFor();
  await secondAccount.getByText("GHS", { exact: true }).waitFor();
  await table.getByText("-350.00", { exact: true }).waitFor();
  await table.getByText("第 1 页 · 葡萄牙语 · OCR").waitFor();
  // A legacy PDF with no language / OCR metadata keeps the original page label.
  await table.getByText("第 2–3 页", { exact: true }).waitFor();
  await capture("table");
  await click("查看", records.filter({ hasText: "境外结算账户.pdf" }));
  await openProof();
  await proofBody.getByText("葡萄牙语 · 拉丁字母 OCR").waitFor();
  await proofBody.getByText("-350.00", { exact: true }).waitFor();
  await proofToggle.getByText("已确认").waitFor();
  await capture("proof-legacy");
  await dialog.locator(".ant-modal-close").click();
  await noDialog();
  await click("更多操作", records.filter({ hasText: "境外结算账户.pdf" }));
  await menu("重新识别整份原件");
  await dialog.getByText(/不能整份重新识别/).waitFor();
  await click("知道了", dialog);
  await noDialog();
  await click("更多操作", records.filter({ hasText: pendingFile }));
  await menu("重新识别整份原件");
  await dialog.getByText(/中文 · Excel 原文/).waitFor();
  assert.equal(await dialog.locator(".ocr-choice").count(), 0);
  await click("取消", dialog);
  await noDialog();
  assert.equal(callsFor("lite_reparse").length, 0);
  await click("更多操作", records.first());
  await menu("重新识别整份原件");
  await dialog.getByText(/共 2 条记录/).waitFor();
  await dialog.locator(".ocr-choice .ant-select").click();
  await page
    .locator(".ant-select-item-option-content")
    .filter({ hasText: "西里尔字母" })
    .click();
  await capture("ocr-choice");
  await click("确认重新识别", dialog);
  await noDialog();
  assert.equal(callsFor("lite_reparse")[0].ocrProfile, "cyrillic");
  // One-off selection must not leak into the next request.
  await click("更多操作", records.first());
  await menu("重新识别整份原件");
  await dialog.getByText("自动选择（推荐）").waitFor();
  await click("确认重新识别", dialog);
  await noDialog();
  assert.equal(callsFor("lite_reparse").length, 2);
  assert.equal(callsFor("lite_reparse")[1].ocrProfile, "auto");
  await page.setViewportSize({ width: 1060, height: 650 });
  await capture("compact");
  for (const selector of [".top", ".grid-scroll", ".records"]) {
    assert(
      await page
        .locator(selector)
        .evaluate((e) => e.scrollWidth <= e.clientWidth + 1),
      selector,
    );
  }
  await page.setViewportSize({ width: 1366, height: 820 });

  await click("选择文件");
  await dialog.getByText("已跳过重复原件").waitFor();
  await click("完成", dialog);
  await noDialog();
  await expectRows(7);
  const query = field("搜索对账单");
  await query.fill("葡萄牙语");
  await expectRows(1);
  await records.first().getByText("境外结算账户.pdf").waitFor();
  await query.fill("00123456 0001");
  await expectRows(1);
  await query.fill("missing");
  await page.getByText("没有匹配的对账单").waitFor();
  await click("查看全部");
  await filter("待复核");
  await expectRows(1);
  await click("导出 Excel");
  await dialog.getByText(/不受当前搜索和筛选影响/).waitFor();
  await click("返回", dialog);
  await noDialog();
  assert.equal(callsFor("lite_export").length, 0);
  await click("导出 Excel");
  await click("确认部分导出", dialog);
  await dialog.getByText("已导出 6 条记录").waitFor();
  assert.equal(callsFor("lite_export")[0].partial, true);
  await click("打开文件", dialog);
  await click("打开所在文件夹", dialog);
  await click("完成", dialog);
  await noDialog();
  assert.deepEqual(
    callsFor("lite_open").map((c) => c.kind),
    ["input", "export", "folder"],
  );

  await click("账户台账");
  await click(/^待确认账户/, dialog);
  await dialog.getByText("账号不完整").waitFor();
  assert.match(
    await dialog.locator(".account-context").innerText(),
    /示例公司.*USD/,
  );
  await click("核对原件", dialog);
  await field("原件内容", dialog)
    .getByText(/期末余额\s+9,043\.50/)
    .waitFor();
  await click("放大原件", dialog);
  await click("125%", dialog);
  await capture("review");
  const actionsBeforeProof = callsFor("lite_action").length;
  await openProof();
  await proofToggle.getByText("待复核").waitFor();
  for (const detail of [
    "工作表 1",
    "中文 · Excel 原文",
    "示例银行",
    "USD",
    day,
    "001-234-560-007",
    "账号有多种写法，请核对台账",
    "月度汇总表 → 期末余额标签",
    "取结单日对应的期末余额",
    "期初余额加收入、减支出，与识别期末一致。",
  ])
    await proofBody.getByText(detail, { exact: true }).waitFor();
  assert.deepEqual(await proof.locator(".proof-amounts dd").allTextContents(), [
    "8,960.00",
    "83.50",
    "0.00",
    "9,043.50",
    "9,043.50",
    "未提供",
  ]);
  await proofBody.locator(".proof-line").last().waitFor();
  await page.setViewportSize({ width: 1440, height: 1000 });
  await capture("proof");
  await page.setViewportSize({ width: 1366, height: 820 });
  await proofToggle.click();
  assert.equal(callsFor("lite_action").length, actionsBeforeProof);
  assert.equal(await field("余额", dialog).inputValue(), "");
  const identity = dialog.locator(".review-identity");
  const suggestion = dialog.locator(".suggested-accounts button").first();
  assert.match(await identity.innerText(), /示例公司[\s\S]*USD/);
  assert.match(await suggestion.innerText(), /示例有限公司[\s\S]*USD/);
  await field("开户行", dialog).fill("示例银行西区");
  await openProof();
  await proofBody.getByText("下方依据不含本次尚未保存的修改。").waitFor();
  await proofBody.getByText("示例银行", { exact: true }).waitFor();
  await proofToggle.click();
  await click("000123456007", dialog);
  assert.equal(await field("账号", dialog).inputValue(), "000123456007");
  await field("账号", dialog).fill(localNumber);
  await click(/^9,043\.50$/, dialog);
  assert.equal(await field("余额", dialog).inputValue(), "9043.50");
  await field("余额", dialog).fill("9,043.50");
  await field("日期", dialog).fill("2026-11-28");
  assert(await button("保存确认", dialog).isDisabled());
  await dialog.getByRole("checkbox", { name: /确认余额可用于月末/ }).check();
  assert(!(await button("保存确认", dialog).isDisabled()));
  await field("日期", dialog).fill("2026-10-31");
  const period = dialog.getByRole("checkbox", { name: /确认按原日期跨期/ });
  await period.waitFor();
  assert(await button("保存确认", dialog).isDisabled());
  await period.check();
  const remember = dialog.getByRole("checkbox", { name: /记住此开户行/ });
  if (!(await remember.isChecked())) await remember.check();
  await click("学习字段位置", dialog);
  await field("搜索原文行", dialog).fill("期末余额");
  await dialog.locator(".label-lines button[aria-pressed]").first().click();
  assert.equal(await field("期末余额标签", dialog).inputValue(), "期末余额");
  await dialog.getByRole("checkbox", { name: /应用到本月同版式/ }).check();
  await capture("field-learning");
  await click("保存确认", dialog);
  await noDialog();

  await filter("全部");
  await expectRows(7);
  await table.getByText(localNumber, { exact: true }).waitFor();
  await table.getByText("9,043.50", { exact: true }).waitFor();
  await table.getByText("已跨期归档").waitFor();
  await query.fill("示例银行西区");
  await expectRows(1);
  await query.fill("");
  await expectRows(7);
  assert(callsFor("lite_preview").length > 0);

  // Excluding one record must leave its source accessible to restore.
  const zero = records.filter({ hasText: "001234560004" });
  await click("更多操作", zero);
  await menu("排除此条");
  await click("确认排除", dialog);
  await noDialog();
  await filter("已排除");
  await expectRows(1);
  await click("更多操作", zero);
  await menu("恢复记录");
  await expectRows(7);
  await filter("全部");
  await click("导出 Excel");
  await dialog.getByText("已导出 7 条记录").waitFor();
  await click("完成", dialog);
  await noDialog();
  assert.deepEqual(
    callsFor("lite_export").map((c) => c.partial),
    [true, false],
  );

  await click("账户台账");
  await click("新增账户", dialog);
  await field("银行账号", dialog).fill("000123456008");
  await dialog.getByText("其他账号、清算号或 IBAN").click();
  await field("其他账号", dialog).fill("DE12 3456 7801\n00004567");
  await field("开户行", dialog).fill("示例银行");
  await field("币种", dialog).fill("eur");
  await field("备注", dialog).fill("示例公司 · 欧元户");
  await field("开户单位", dialog).fill("示例有限公司");
  await field("单位简称", dialog).fill("示例");
  await field("已销户", dialog).click();
  await click("保存账户", dialog);
  await dialog.getByText("000123456008", { exact: true }).waitFor();
  await field("搜索账户", dialog).fill("DE1234567801");
  assert.equal(await dialog.locator("tbody tr").count(), 1);
  await dialog.getByText("其他账号 · 2", { exact: true }).click();
  await dialog.getByText("00004567", { exact: true }).waitFor();
  await field("搜索账户", dialog).fill("");
  await dialog.getByText("001234560001", { exact: true }).waitFor();
  await button("编辑", dialog).first().click();
  await field("开户行", dialog).fill("Ecobank Ghana Limited");
  await click("保存账户", dialog);
  await dialog.getByText(/Ecobank Ghana Limited/).waitFor();
  assert(state.accounts.at(-1).closed);
  await dialog.getByRole("checkbox", { name: /选择 STANBIC/ }).check();
  await click(/^批量填写单位/, dialog);
  await field("开户单位", dialog).fill("海港有限公司");
  await field("单位简称", dialog).fill("海港");
  await click("保存单位", dialog);
  await dialog.getByText(/海港有限公司/).waitFor();
  await capture("accounts");
  await click(/^格式记忆/, dialog);
  await dialog.getByText("001-234-560-007", { exact: true }).waitFor();
  await dialog.getByText("期末余额 → 期末余额", { exact: true }).waitFor();
  assert.match(
    await dialog.locator(".account-context").first().innerText(),
    /示例有限公司.*USD/,
  );
  await field("搜索账号信息", dialog).fill(localNumber);
  await click("删除记忆", dialog);
  await click("确认删除");
  await dialog.getByText("没有找到匹配项").waitFor();
  assert(!state.rules.some((r) => r.account_id === "D"));
  // The removed rule no longer has a trigger. Focus returns to the search
  // box so that Escape closes this dialog, never the page behind it.
  await dialog.locator('input[aria-label="搜索账号信息"]:focus').waitFor();
  await page.keyboard.press("Escape");
  await noDialog();

  await click("应收清单");
  await dialog.getByText("月末已覆盖").waitFor();
  await capture("scope");
  await dialog.getByRole("checkbox", { name: /选择 STANBIC/ }).uncheck();
  await click("保存本月清单", dialog);
  await noDialog();
  assert(!state.receipts.find((r) => r.account_id === "C").expected);
  await filter("未收到");
  await page
    .getByRole("table", { name: "未收到对账单的账户" })
    .getByText("001234560011")
    .waitFor();
  await filter("全部");
  await query.fill(localNumber);
  await expectRows(1);
  await click("查看", records.first());
  const balanceBefore = await field("余额", dialog).inputValue();
  const dateBefore = await field("日期", dialog).inputValue();
  await page.setViewportSize({ width: 1060, height: 650 });
  await openProof();
  await proofBody.getByText("人工确认台账账户").waitFor();
  await proofBody.getByText("示例银行", { exact: true }).waitFor();
  await proofBody.getByText(/^已人工确认/).waitFor();
  await proofBody.getByText(/确认前的提示.*请核实收款账号及期末余额/).waitFor();
  await proofBody.getByText(day, { exact: true }).waitFor();
  assert.equal(dateBefore, "2026-10-31");
  assert.equal(await field("开户行", dialog).inputValue(), "示例银行西区");
  await proofToggle.click();
  await dialog.locator(".pick-known").click();
  const choice = page
    .locator(".ant-select-item-option-content")
    .filter({ hasText: "001234560002" });
  await choice.waitFor();
  assert.match(await choice.innerText(), /示例有限公司[\s\S]*GHS/);
  assert(
    await choice
      .locator(".account-choice")
      .evaluate((el) => el.scrollWidth <= el.clientWidth + 1),
  );
  await capture("picker");
  await choice.click();
  assert.match(await identity.innerText(), /示例有限公司[\s\S]*GHS/);
  assert.equal(await field("余额", dialog).inputValue(), balanceBefore);
  assert.equal(await field("日期", dialog).inputValue(), dateBefore);
  await page.setViewportSize({ width: 1366, height: 820 });
  await dialog.locator(".pick-known").click();
  await page
    .locator(".ant-select-item-option-content")
    .filter({ hasText: "001234560011" })
    .click();
  assert.match(await identity.innerText(), /待补单位[\s\S]*NGN/);
  assert.doesNotMatch(await identity.innerText(), /示例有限公司/);
  await dialog.locator(".pick-known").click();
  await page
    .locator(".ant-select-item-option-content")
    .filter({ hasText: localNumber })
    .click();
  assert.match(await identity.innerText(), /示例公司（西区）[\s\S]*USD/);
  await capture("linked");
  await click("保存确认", dialog);
  await noDialog();
  await query.fill("");
  await expectRows(7);
  for (const name of ["对账单明细", "月度收件清单", "账户台账"]) {
    await click("更多导出选项");
    await menu(name);
    await click("完成", dialog);
    await noDialog();
  }
  assert.deepEqual(
    callsFor("lite_export")
      .slice(-3)
      .map((c) => c.kind),
    ["details", "checklist", "ledger"],
  );
  await click("更多操作", records.first());
  await menu("转到其他月份");
  await dialog.getByText(/共 2 条记录/).waitFor();
  await dialog.locator(".move-month").click();
  await page
    .locator(".ant-select-item-option-content")
    .filter({ hasText: "2026年10月" })
    .click();
  await click("确认转移", dialog);
  await noDialog();
  await expectRows(5);
  await click("清空本月记录");
  await click("确认清空", dialog);
  await noDialog();
  await empty.waitFor();
  assert.equal(state.rows.length, 0);
  assert.equal(state.accounts.length, 6);
  assert.equal(state.rules.length, 1);
  await click("账户台账");
  await dialog.getByText("000123456008", { exact: true }).waitFor();
  await click(/^格式记忆/, dialog);
  await dialog.getByText("多账户对账单", { exact: true }).waitFor();
  await click(/^账户清单/, dialog);
  await click("台账工具");
  await menu("获取台账模板");
  await dialog.getByText("账户台账模板已就绪").waitFor();
  await click("完成", dialog);
  await click("台账工具");
  await menu("从历史对账单建档");
  await dialog.getByText("历史对账单", { exact: true }).waitFor();
  await click("取消", dialog);
  await click("导入台账", dialog);
  await dialog.getByText("银行台账.xlsx").waitFor();
  await capture("import");
  assert(
    !(await dialog.getByRole("checkbox", { name: "导入第 3 行" }).isChecked()),
  );
  assert(
    await dialog.getByRole("checkbox", { name: "导入第 4 行" }).isDisabled(),
  );
  await click("导入所选 1 行", dialog);
  await dialog
    .getByRole("table", { name: "账户清单" })
    .getByText("000123456099", { exact: true })
    .waitFor();
  assert.deepEqual(errors, []);
  console.log("Lite UI smoke passed");
} finally {
  await browser.close();
}

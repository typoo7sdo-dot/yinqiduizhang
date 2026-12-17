// Build with npm run build:lite first. This browser uses only memory-backed
// IPC fixtures and assets under .build/lite-dist. No system dialogs or projects.
import assert from "node:assert/strict";
import { mkdir } from "node:fs/promises";
import { chromium } from "playwright-core";

const origin = "http://lite.test";
const screenshots = process.argv.includes("--screenshots");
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
  ];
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
    legacy: true,
  };
  const legacy = {
    token: "migration",
    files: [
      {
        source: "legacy-1",
        file: "企业对账单（示例）.pdf",
        rows: 3,
        month: "2026-11",
      },
      { source: "legacy-2", file: "银行流水（示例）.xlsx", rows: 1, month: "" },
    ],
    accounts: 3,
    rules: 1,
    exports: 1,
    extra: 2,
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
        { id: "1a", matched: "A" },
      ),
      row(
        "one",
        "Ecobank · 账户汇总.pdf",
        "ECOBANK",
        accounts[1].account,
        "39640.00",
        { id: "1b", currency: "GHS" },
      ),
    ],
    [
      row("two", pendingFile, "示例银行", "", "", {
        raw_account: "001-234-560-007",
        format: "summary",
        format_name: "月度账户对账单",
        candidates: ["9043.50"],
        status: "pending",
        issues: ["请核实收款账号及期末余额"],
        evidence: [
          "账户编号  001-234-560-007",
          "结单日  2026-11-30",
          "期末余额  USD 9,043.50",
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
      }),
    ],
    [
      row("six", "本币账户 · 月结单.pdf", "GCB", "001234560006", "9815.64", {
        currency: "GHS",
      }),
    ],
  ];
  function change(p) {
    if (p.action === "settings") {
      state.allow_missing_bank = p.allow_missing_bank;
    } else if (p.action === "move") {
      assert.equal(p.month, "2026-10");
      assert.equal(p.source, "one");
      state.rows = state.rows.filter((r) => r.source !== p.source);
    } else if (p.action === "review") {
      const target = state.rows.find((r) => r.id === p.id);
      assert(target);
      assert.equal(p.remember, true);
      assert.equal(p.account, localNumber);
      assert.equal(p.balance, "9043.50");
      assert.equal(p.bank, "示例银行西区");
      assert.equal(p.date, "2026-10-31");
      assert.equal(p.confirm_period, true);
      Object.assign(target, {
        account: p.account,
        balance: p.balance,
        date: p.date,
        bank: p.bank,
        confirmed_month: state.month,
        status: "confirmed",
        matched: "D",
        issues: [],
      });
      accounts.push({
        id: "D",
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
        accounts.push({ ...p, id: "E" });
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
    return state;
  }
  function invoke(cmd, args = {}) {
    calls.push({ cmd, ...args });
    if (cmd === "lite_home") return home;
    if (cmd === "lite_legacy") return legacy;
    if (cmd === "lite_migrate") {
      assert.equal(args.token, "migration");
      assert.deepEqual(args.months, {
        "legacy-1": "2026-11",
        "legacy-2": "2026-10",
      });
      return open(args.name);
    }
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
    if (cmd === "lite_snapshot") return state;
    if (cmd === "lite_pick") {
      if (args.mode === "scan") return [];
      if (args.mode === "files")
        return [{ token: "duplicate", file: files[0][0].file }];
      assert.equal(args.mode, "folder");
      return files.map(([r]) => ({ file: r.file, token: r.source }));
    }
    if (cmd === "lite_read") {
      if (args.token === "duplicate")
        return { added: 0, message: "已跳过重复原件" };
      const entries = files.find(([r]) => r.source === args.token);
      assert(entries);
      state.rows.push(...entries);
      state.rev++;
      return { added: entries.length, message: "" };
    }
    if (cmd === "lite_preview") {
      assert.equal(args.source, "two");
      assert.equal(args.page, 1);
      return { text: preview, image: "" };
    }
    if (cmd === "lite_open") {
      assert(["folder", "export", "root", "input"].includes(args.kind));
      return null;
    }
    assert.equal(args.rev, state.rev, "stale task revision in " + cmd);
    if (cmd === "lite_action") return change(args.payload);
    if (cmd === "lite_export") {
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
  return { invoke, calls, state };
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
    await route.fulfill({ path: ".build/lite-dist/" + file });
  });
  const { invoke, calls, state } = syntheticDesk();
  await page.exposeFunction("mockLite", (...args) => {
    try {
      return invoke(...args);
    } catch (e) {
      errors.push(e.message);
      throw e;
    }
  });
  await page.addInitScript(() => {
    window.__TAURI_INTERNALS__ = {
      invoke: (...args) => window.mockLite(...args),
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
      path: ".build/lite-" + name + ".png",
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
  await capture("home");
  await click("打开项目"); // cancel the native dialog
  await click(/^管理中心/);
  await closeProject();
  await click("迁移旧版资料");
  const copy = button("选择位置并复制", dialog);
  await copy.waitFor();
  assert(await copy.isDisabled());
  await field("银行流水（示例）.xlsx 归档月份", dialog).fill("2026-10");
  await capture("migrate");
  await click("选择位置并复制", dialog);
  await noDialog();
  await closeProject();
  await click("新建项目");
  await field("项目名称", dialog).fill("西非大区");
  await click("选择位置并创建", dialog);
  await noDialog();
  await page.getByRole("heading", { name: "创建第一个月份" }).waitFor();
  assert.equal(callsFor("lite_month").length, 0);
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
  await noDialog();
  assert.equal(callsFor("lite_read").length, 6);
  assert.deepEqual(
    (await table.locator("thead th").allTextContents()).slice(0, 4),
    ["开户行", "账号", "余额", "日期"],
  );
  assert.equal(
    await records.filter({ hasText: "Ecobank · 账户汇总.pdf" }).count(),
    2,
  );
  await table.getByText("275,130.20", { exact: true }).waitFor();
  await table.getByText("-350.00", { exact: true }).waitFor();
  await capture("table");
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

  await click("复核", records.first());
  await field("原件内容", dialog)
    .getByText(/期末余额\s+9,043\.50/)
    .waitFor();
  await click("放大原件", dialog);
  await click("125%", dialog);
  await capture("review");
  await field("开户行", dialog).fill("示例银行西区");
  await field("账号", dialog).fill(localNumber);
  await click(/^9,043\.50$/, dialog);
  assert.equal(await field("余额", dialog).inputValue(), "9043.50");
  await field("余额", dialog).fill("9,043.50");
  await field("日期", dialog).fill("2026-10-31");
  const period = dialog.getByRole("checkbox", { name: /确认按原日期跨期/ });
  await period.waitFor();
  assert(await button("保存确认", dialog).isDisabled());
  await period.check();
  const remember = dialog.getByRole("checkbox", { name: /记住此开户行/ });
  if (!(await remember.isChecked())) await remember.check();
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

  await click("账号管理");
  await click("新增账号", dialog);
  await field("银行账号", dialog).fill("000123456008");
  await field("开户行", dialog).fill("示例银行");
  await field("币种", dialog).fill("eur");
  await field("备注", dialog).fill("示例公司 · 欧元户");
  await click("保存账号", dialog);
  await dialog.getByText("000123456008", { exact: true }).waitFor();
  await button("编辑", dialog).first().click();
  await field("开户行", dialog).fill("Ecobank Ghana Limited");
  await click("保存账号", dialog);
  await dialog.getByText(/Ecobank Ghana Limited/).waitFor();
  await capture("accounts");
  await click(/^格式记忆/, dialog);
  await dialog.getByText("001-234-560-007", { exact: true }).waitFor();
  await field("搜索账号信息", dialog).fill(localNumber);
  await click("删除记忆", dialog);
  await click("确认删除");
  await dialog.getByText("没有找到匹配项").waitFor();
  // The removed rule no longer has a trigger. Focus returns to the search
  // box so that Escape closes this dialog, never the page behind it.
  await dialog.locator('input[aria-label="搜索账号信息"]:focus').waitFor();
  await page.keyboard.press("Escape");
  await noDialog();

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
  assert.equal(state.accounts.length, 5);
  assert.equal(state.rules.length, 1);
  await click("账号管理");
  await dialog.getByText("000123456008", { exact: true }).waitFor();
  await click(/^格式记忆/, dialog);
  await dialog.getByText("多账户对账单", { exact: true }).waitFor();
  assert.deepEqual(errors, []);
  console.log("Lite UI smoke passed");
} finally {
  await browser.close();
}

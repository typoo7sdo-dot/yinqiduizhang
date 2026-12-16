// Exercise the built UI in a disposable browser context with synthetic IPC replies only.
import { chromium } from "playwright-core";
import { mkdir } from "node:fs/promises";
import assert from "node:assert/strict";
const browser = await chromium.launch({ channel: "msedge", headless: true });
try {
  const page = await browser.newPage({
    viewport: { width: 1366, height: 768 },
  });
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.setDefaultTimeout(8000);
  await page.route("**/*", async (route) => {
    const url = new URL(route.request().url());
    if (url.origin !== "http://bankdesk.test") return route.abort();
    const path = url.pathname === "/" ? "index.html" : url.pathname.slice(1);
    if (!/^(index.html|logo.svg|assets\/[\w.-]+)$/.test(path))
      return route.abort();
    await route.fulfill({ path: "dist/" + path });
  });

  const screenshots = process.argv.includes("--screenshots");
  if (screenshots) await mkdir(".build", { recursive: true });
  async function capture(stage) {
    if (screenshots)
      await page.screenshot({
        path: ".build/" + stage + ".png",
        animations: "disabled",
      });
  }
  await page.addInitScript(() => {
    const query = new URLSearchParams(location.search);
    const memoryOnly = query.has("memory");
    const manualOnly = query.has("manual") || memoryOnly;
    const duplicateOnly = query.has("duplicates");
    const filesOnly = query.has("files");
    const intradayOnly = query.has("intraday");
    const combinedOnly = query.has("combined");
    const company = "示例一公司";
    const firm = [
      "示例一公司",
      "示例二公司",
      "示例三公司",
      "示例四公司",
      "示例五公司",
      "示例六公司",
    ];
    const doc = (kind, i) => ({
      company: firm[i % 6],
      kind,
      path: "资料" + i + ".pdf",
      selected: true,
      done: false,
      sheets: [],
      scanned: [],
      count: 0,
      hash: "test" + i,
      error: "",
    });
    const task = {
      id: "demo",
      month: "2026-11",
      updated: "1",
      rows: [],
      docs: [],
    };
    task.scope = {
      confirmed: false,
      confirmed_at: "",
      from_month: "",
      accounts: [],
    };
    task.tracking = { prior: "", items: [] };
    task.closing = { closed: false, versions: [], reminders: {}, reopened: "" };
    let step = 1;
    function save() {
      task.updated = String(++step);
      return structuredClone(task);
    }
    function row(i) {
      return {
        id: String(i),
        source: i,
        page: 1,
        end_page: 1,
        state: i === 0 ? "pending" : "auto",
        bank: "示例银行",
        currency: "USD",
        date: "2026-11-30",
        amounts:
          task.docs[i].kind === "form"
            ? ["1100", "1000", "1000", "1000"]
            : ["1000"],
        issues: i === 0 ? ["请对照原件"] : [],
        aliases: [],
        account:
          i === 6
            ? "000123"
            : i === 7
              ? "000321"
              : i === 0
                ? "000321"
                : "01234" + i,
        raw_account: "",
        dash: [],
        candidates: ["1000.00"],
        evidence: ["第 1 页 · Closing Balance 1,000.00"],
        blanks: [false],
        note: "",
        conflict: [],
        layout: "示例版式",
      };
    }
    const deferred = new Set();
    function suggestions() {
      const results = [];
      function suggest(id, record, warning) {
        const r = task.rows.find((v) => v.id === record);
        if (!r || task.scope.accounts.some((a) => a.id === id)) return;
        const source = task.docs[r.source];
        const count = (kind) =>
          task.rows.filter(
            (v) =>
              v.account === r.account &&
              v.bank === r.bank &&
              v.currency === r.currency &&
              task.docs[v.source].company === source.company &&
              task.docs[v.source].kind === kind,
          ).length;
        results.push({
          account: {
            id,
            company: source.company,
            bank: r.bank,
            account: r.account,
            currency: r.currency,
            opened: "",
            closed: "",
            waiver: "",
            waived_at: "",
            source: "本月",
          },
          record,
          statements: count("bank"),
          forms: count("form"),
          warning,
          deferred: deferred.has(id),
        });
      }
      suggest("A", "bank-123", "");
      suggest(
        "B",
        "0",
        task.rows[0]?.state === "pending" ? "原件待复核" : "长短账号待核对",
      );
      return results;
    }
    window.readTestScope = () => ({
      confirmed: task.scope.confirmed,
      accounts: task.scope.accounts.map((a) => a.id),
      candidates: suggestions().map((s) => s.account.id),
      deferred: [...deferred],
    });
    // A separate page load isolates this pair from the scope, review and
    // import fixtures. The IDs deliberately differ from the source indices.
    const bank_id = "bank-only",
      form_id = "form-only";
    const balance = memoryOnly ? "15640.80" : "12540.80",
      local = "0012345678",
      extended = "GH0012345678";
    const branch = "示例银行海港支行";
    const dateEnd = memoryOnly ? "2026-12-31" : "2026-11-30";
    const manual = { banks: [], forms: [], recommendations: [], links: [] };
    const combined = { banks: [], forms: [], groups: [] };
    const combinedLog = [];
    if (combinedOnly) {
      const main = "001234560001",
        second = "001234560002";
      const note = main + "（1,240.75 美元） + " + second + "（825.50 美元）";
      task.month = "2026-10";
      task.closing.closed = query.has("closed");
      task.docs = ["bank", "bank", "form"].map((kind, i) => ({
        ...doc(kind, i),
        done: true,
        company,
        count: i === 2 ? 2 : 1,
        path: [
          "Ecobank 美元对账单.pdf",
          "Ecobank 余额报告.pdf",
          "10 月余额调节表.pdf",
        ][i],
      }));
      const due = "2026-10-31";
      task.rows = [main, second, main].map((account, i) => ({
        ...row(i),
        id: "part-" + i,
        bank: "ECOBANK",
        account,
        raw_account: account,
        currency: "USD",
        date: i === 1 ? "" : due,
        page: i === 2 ? 2 : 1,
        end_page: i === 2 ? 2 : 1,
        state: i === 1 ? "pending" : "auto",
        amounts: [["1240.75"], [""], Array(4).fill("2066.25")][i],
        candidates: i === 1 ? ["825.50"] : [],
        issues: i === 1 ? ["仅有期初余额，请核实"] : [],
        evidence: [
          ["Account Number\t" + main, "Closing balance\tUSD 1,240.75"],
          [
            "Account Balances Report",
            "Account Number\t" + second,
            "Opening Ledger\tUSD 825.50",
          ],
          [
            "银行余额调节表",
            "账号\t" + main,
            "币种\tUSD",
            "截止日\t" + due,
            "企业日记账余额\t2,066.25",
            "银行余额\t2,066.25",
            "合并依据",
            note,
          ],
        ][i],
      }));
      const members = task.rows.map((r, i) => ({
        id: r.id,
        company,
        bank: r.bank,
        currency: r.currency,
        date: due,
        account: r.account,
        amount: r.amounts[0] || r.candidates[0],
        opening: i === 1,
        report_date: i === 1 ? "2026-11-03" : "",
      }));
      combined.banks = [
        members[0],
        members[1],
        { ...members[0], company: firm[1], account: "foreign", id: "foreign" },
      ];
      combined.forms = [members[2]];
      combined.groups = [
        {
          form_id: members[2].id,
          bank_ids: [members[0].id, members[1].id],
          note,
          confirmed: false,
          warning: query.has("warning") ? "请核实备注与原件金额" : "",
        },
      ];
      window.readCombined = () => combinedLog;
    }
    function applyCombined(payload) {
      const group = combined.groups[0];
      if (
        !group ||
        task.closing.closed ||
        payload.form_id !== group.form_id ||
        group.warning
      )
        throw Error("不可修改的合并组");
      const link = payload.action === "link";
      if (group.confirmed === link || (!link && payload.action !== "undo"))
        throw Error("合并操作错误");
      if (
        link &&
        (!payload.verified ||
          !payload.opening_verified ||
          !payload.note ||
          JSON.stringify(payload.bank_ids) !== JSON.stringify(group.bank_ids))
      )
        throw Error("请核实所选的分户和期初余额口径");
      group.confirmed = link;
      combinedLog.push(payload.action);
      Object.assign(
        task.rows[1],
        link
          ? { date: "2026-10-31", state: "confirmed", amounts: ["825.50"] }
          : { date: "", state: "pending", amounts: [""] },
      );
      combined.banks[1].opening = !link;
      return save();
    }
    // Deliberately shuffle the form pages. All three bank rows share one
    // source and page, and the two USD accounts need separate identities.
    const intraday = [];
    const batches = [];
    if (intradayOnly) {
      task.docs = ["bank", "form"].map((kind, i) => ({
        ...doc(kind, i),
        company,
        path: i ? "示例余额调节表.pdf" : "Ecobank 示例账户汇总.pdf",
        done: true,
        count: i ? 3 : 1,
      }));
      for (const [i, [currency, available, page]] of [
        ["USD", "1240.75", 3],
        ["GHS", "63000.00", 1],
        ["USD", "825.50", 2],
      ].entries()) {
        const account = "000000000000" + (i + 1);
        const formBalance =
          i === 2 && query.has("difference") ? "825.51" : available;
        const bank = {
          ...row(0),
          id: "eco-" + i,
          bank: "ECOBANK",
          layout: "ecobank-intraday",
          account,
          raw_account: account,
          currency: "",
          date: "",
          amounts: [""],
          candidates: [available],
          issues: ["仅见可用余额，请核实月末账面余额"],
          evidence: [
            "Account : " + account + "\tOpening Available : " + available,
            "Account Name : EXAMPLE LTD\tCurrent Available : " + available,
            "No Activities Found To Display",
          ],
        };
        const form = {
          ...row(1),
          id: "eco-form-" + page,
          bank: "ECO",
          page,
          end_page: page,
          account,
          raw_account: account,
          currency,
          amounts: Array(4).fill(formBalance),
          blanks: Array(4).fill(false),
          candidates: [],
          evidence: ["开户银行：ECO\t账号：" + account + "\t币种：" + currency],
        };
        intraday.push({ bank, form, agrees: formBalance === available });
      }
      task.rows = [
        ...intraday.map((p) => p.bank),
        ...intraday.map((p) => p.form).sort((a, b) => a.page - b.page),
      ];
      window.readTestIntraday = () => ({
        batches,
        pending: intraday
          .filter(({ bank }) => bank.state === "pending")
          .map(({ bank }) => bank.id),
      });
    }
    function confirmIntraday(ids) {
      const eligible = intraday.filter(
        ({ bank, agrees }) => bank.state === "pending" && agrees,
      );
      const expected = eligible.map(({ bank }) => bank.id);
      if (!expected.length || JSON.stringify(ids) !== JSON.stringify(expected))
        throw Error("应仅提交同一页核实通过的对账单记录 ID");
      batches.push(ids);
      for (const { bank, form } of eligible) {
        Object.assign(bank, {
          currency: form.currency,
          date: form.date,
          amounts: [bank.candidates[0]],
          state: "confirmed",
        });
      }
      return save();
    }
    const recommended = {
      bank_id,
      form_id,
      reason: "公司、银行、币种和截止日相同，调节表银行余额与对账单一致",
    };
    if (manualOnly) {
      task.docs = ["bank", "form"].map((kind, i) => ({
        ...doc(kind, i),
        company,
        done: true,
        count: 1,
        sheets: [i ? "调节表" : "Statement"],
        path: i
          ? "示例一公司/11月余额调节表.xlsx"
          : "示例一公司/11月银行对账单.xlsx",
      }));
      task.rows = [bank_id, form_id].map((id, i) => ({
        ...row(i),
        id,
        account: i ? local : extended,
        raw_account: i ? local : extended,
        amounts: Array(i ? 4 : 1).fill(balance),
        blanks: Array(i ? 4 : 1).fill(false),
        state: "auto",
        issues: [],
        candidates: [balance],
        evidence: i
          ? [
              "单位名称\t" + company,
              "开户银行\t示例银行",
              "银行账号\t" + local,
              "截止日期\t2026-11-30",
              "币种\tUSD",
              "企业日记账余额\t12,540.80",
              "银行对账单余额\t12,540.80",
              "企业调节后余额\t12,540.80",
              "银行调节后余额\t12,540.80",
            ]
          : [
              "Account Name\t" + company,
              "Bank\t示例银行",
              "Account No.\t" + extended,
              "Statement Date\t2026-11-30",
              "Currency\tUSD",
              "Opening Balance\t10,000.00",
              "Total Credits\t3,000.00",
              "Total Debits\t459.20",
              "Closing Balance\t12,540.80",
            ],
      }));
      manual.banks = [bank_id];
      manual.forms = [form_id];
      manual.recommendations = [recommended];
    }
    // The December statement omits both its number and cutoff. Its opening
    // agrees with November's ending; neither amount is December's ending.
    if (memoryOnly) {
      task.month = "2026-12";
      task.docs[0].path = company + "/12月银行流水.xlsx";
      task.docs[1].path = company + "/12月余额调节表.xlsx";
      const [b, f] = task.rows;
      Object.assign(b, {
        account: "",
        raw_account: "",
        date: "",
        state: "pending",
        issues: ["请核实账户归属和截止日期"],
        opening_balance: "12540.80",
        evidence: [
          "Account Name\t" + company,
          "Bank\t示例银行",
          "Currency\tUSD",
          "Opening Balance\t12,540.80",
          "2026-12-04 收入\t3,300.00",
          "2026-12-21 支出\t200.00",
          "Closing Balance\t15,640.80",
        ],
      });
      f.date = dateEnd;
      f.bank = branch;
      f.evidence = [
        "单位名称\t" + company,
        "开户银行\t" + branch,
        "银行账号\t" + local,
        "截止日期\t" + dateEnd,
        "币种\tUSD",
        "企业日记账余额\t15,640.80",
        "银行对账单余额\t15,640.80",
        "企业调节后余额\t15,640.80",
        "银行调节后余额\t15,640.80",
      ];
      recommended.reason = "公司、银行和币种与其他月份匹配记忆一致";
      manual.hints = [
        {
          bank_id,
          form_id,
          account: local,
          bank: branch,
          month: query.has("earlier") ? "2027-01" : "2026-11",
          state: "suggest",
          reason: query.has("earlier")
            ? "请核实账户及账期"
            : "本月期初与上月期末一致，请核实账户及账期",
        },
      ];
    }
    // The rule revision is independent of the monthly task revision.
    const rule = {
      id: "prior",
      company,
      bank: branch,
      account: local,
      currency: "USD",
      month: "2026-11",
      enabled: true,
      source_bank: "示例银行",
      source_account: "",
      layout: "银行流水",
      uses: 1,
    };
    const memories = {
      revision: "rules-0",
      rules: [
        rule,
        {
          ...rule,
          id: "second",
          company: firm[1],
          bank: "示例银行南城支行",
          currency: "CNY",
          source_account: "CN0012345691",
          account: "0012345691",
          layout: "月度对账单",
          uses: 2,
        },
        {
          ...rule,
          id: "off",
          company: firm[2],
          bank: "示例银行新城支行",
          currency: "EUR",
          account: "0012345692",
          enabled: false,
          uses: 1,
        },
      ],
      available: [
        {
          id: "history",
          month: "2026-10",
          company: firm[3],
          bank: "示例银行东城支行",
          account: "0023456700",
          currency: "USD",
        },
      ],
    };
    const operations = [];
    function changeMemory(p) {
      if (p.action === "list") return structuredClone(memories);
      if (p.revision !== memories.revision) throw Error("匹配记忆版本错误");
      const current = memories.rules.find((r) => r.id === p.id);
      if (p.action === "import") {
        if (
          p.ids?.length !== 1 ||
          p.ids[0] !== "history" ||
          !memories.available.length
        )
          throw Error("历史匹配选择错误");
        memories.rules.push({ ...rule, ...memories.available.pop() });
      } else if (!current) throw Error("缺少规则标识");
      else if (p.action === "edit") {
        if (!p.account || !p.bank) throw Error("匹配记忆缺少账户信息");
        Object.assign(current, { bank: p.bank, account: p.account });
      } else if (p.action === "enable" || p.action === "disable") {
        current.enabled = p.action === "enable";
      } else if (p.action === "delete") {
        memories.rules = memories.rules.filter((r) => r.id !== p.id);
      } else throw Error("未知记忆操作");
      operations.push(p.action);
      memories.revision = "rules-" + operations.length;
      return structuredClone(memories);
    }
    window.readTestMemory = () => ({
      operations: operations.slice(),
      accounts: memories.rules.map((r) => r.account),
      rows: task.rows.map((r) => [r.account, r.date, r.amounts[0], r.state]),
      remembered: manual.remembered?.length ?? 0,
    });
    function manualAction(p) {
      if (!manualOnly || p.bank_id !== bank_id || p.form_id !== form_id)
        throw Error("匹配原件标识错误");
      const [existing] = manual.links;
      if (p.action === "remember" && existing?.state === "linked") {
        manual.remembered = [{ bank_id, form_id }];
        return save();
      }
      if (p.action === "undo" && existing) {
        task.rows = structuredClone([
          existing.original_bank,
          existing.original_form,
        ]);
        manual.links = [];
        manual.remembered = [];
        manual.banks = [bank_id];
        manual.forms = [form_id];
        manual.recommendations = [recommended];
        return save();
      }
      if (existing || !["link", "defer"].includes(p.action))
        throw Error("手工匹配状态错误");
      const link = p.action === "link";
      const { account, bank, currency, date, note } = p;
      if (
        link &&
        (account !== local ||
          bank !== (memoryOnly ? branch : "示例银行") ||
          currency !== "USD" ||
          date !== dateEnd ||
          p.remember !== !memoryOnly ||
          note !== "银行回函已核实本地账户及账期" ||
          p.identity_verified !== true ||
          p.period_verified !== true)
      )
        throw Error("本地账号、日期或原件核实信息有误");
      const [original_bank, original_form] = structuredClone(task.rows);
      manual.links = [
        {
          bank_id,
          form_id,
          account: account ?? "",
          bank: bank ?? "",
          currency: currency ?? "",
          date: date ?? "",
          note: note ?? "",
          state: link ? "linked" : "deferred",
          at: memoryOnly ? "2027-01-01 10:30:00" : "2026-12-01 10:30:00",
          original_bank,
          original_form,
        },
      ];
      manual.banks = [];
      manual.forms = [];
      manual.recommendations = [];
      if (link && p.remember) manual.remembered = [{ bank_id, form_id }];
      if (link)
        task.rows = task.rows.map((r) => ({
          ...r,
          account,
          bank,
          currency,
          date,
          state: memoryOnly ? r.state : "confirmed",
        }));
      return save();
    }
    window.readTestManual = () => ({
      state: manual.links[0]?.state ?? "pending",
      accounts: task.rows.map((r) => r.account),
      recommendations: manual.recommendations.length,
    });
    // Two distinct originals agree on one account. The other account differs
    // by one cent. A same-page manual copy is already in the exclusion log.
    const reviewCalls = [];
    if (duplicateOnly) {
      task.docs = ["月末对账单", "网银流水", "美元对账单", "美元明细"].map(
        (name, i) => ({
          ...doc("bank", i),
          company,
          done: true,
          count: 1,
          path: company + "/11月" + name + ".xlsx",
          sheets: ["Statement"],
        }),
      );
      task.rows = [balance, balance, "9850.10", "9850.11"].map((value, i) => {
        const account = i < 2 ? local : "0012345699";
        return {
          ...row(i),
          id: "statement-" + i,
          account,
          raw_account: account,
          state: "confirmed",
          issues: [],
          amounts: [value],
          candidates: [value],
          conflict: ["statement-" + (i ^ 1)],
          conflict_kind: i < 2 ? "duplicate" : "balance",
          evidence: [
            "Account Name\t" + company,
            "Bank\t示例银行",
            "Account No.\t" + account,
            "Statement Date\t2026-11-30",
            "Currency\tUSD",
            "Closing Balance\t" + value,
          ],
        };
      });
      task.rows.push({
        ...task.rows[0],
        id: "manual:copy",
        raw_account: "",
        evidence: [],
        candidates: [],
        issues: ["手工新增，请核对原件"],
        state: "excluded",
        conflict: [],
        conflict_kind: "",
        duplicate_of: task.rows[0].id,
      });
      window.readTestDuplicates = () => ({
        calls: reviewCalls.slice(),
        excluded: task.rows
          .filter((r) => r.state === "excluded")
          .map((r) => r.id),
      });
    }
    function duplicateReview({ row: edited, action }) {
      reviewCalls.push(action);
      if (action === "choose" && edited.id === "statement-0") {
        for (const item of task.rows.slice(0, 2)) {
          item.state = item.id === edited.id ? "confirmed" : "excluded";
          item.conflict = [];
          item.conflict_kind = "";
        }
      } else if (action === "add" && edited.source === 2 && edited.page === 1) {
        task.rows.push({
          ...row(edited.source),
          id: "manual:new",
          state: "draft",
          bank: "",
          account: "",
          currency: "",
          date: "",
          amounts: [""],
          candidates: [],
          evidence: [],
          issues: ["手工新增，请核对原件"],
        });
      } else throw Error("重复记录处理参数错误");
      return save();
    }
    // File slots are permanent. Restoring an original appends a new slot and
    // leaves the archived one hidden, even when both have the same filename.
    const versions = [],
      fileEvents = [];
    let staged;
    if (filesOnly) {
      task.docs = [
        "月末美元对账单.pdf",
        "结算户流水.pdf",
        "结算户旧副本.pdf",
        "外币余额调节表.xlsx",
      ].map((name, i) => ({
        ...doc(i === 3 ? "form" : "bank", i),
        company,
        path: company + "/" + name,
        done: true,
        count: 1,
        sheets: i === 3 ? ["调节表"] : [],
      }));
      // A prior failed import has no usable records. Only this stale slot
      // can be merged into the replacement of the overwritten statement.
      task.docs[2].count = 0;
      task.docs[2].error = "文件无法识别";
      task.rows = [0, 1, 3].map((i) => ({
        ...row(i),
        state: "confirmed",
        issues: [],
      }));
      task.closing.closed = true;
      task.closing.versions.push({
        operator: "测试经办人",
        at: "2026-12-01 09:00:00",
        open: 0,
        checks: [],
      });
      task.source_status = [
        { index: 1, state: "changed", message: "原件内容已变更" },
        { index: 2, state: "missing", message: "找不到原件" },
        { index: 3, state: "changed", message: "原件内容已变更" },
      ];
      window.readTestFiles = () => ({
        events: fileEvents,
        active: task.docs.flatMap((d, i) => (d.selected ? [i] : [])),
        closed: task.closing.closed,
        statuses: task.source_status.length,
      });
    }
    function previewChange({ index, action }) {
      const d = task.docs[index];
      fileEvents.push([action, index]);
      if (action === "replace")
        throw Error(
          "未识别到账户或余额，请检查文件、单据类型和内容。旧记录已保留",
        );
      const original = task.rows.filter((r) => r.source === index);
      let rows = original;
      if (action === "restore")
        rows = versions.find((v) => v.index === index).rows;
      if (action === "remove") rows = [];
      if (action === "current")
        rows = [{ ...original[0], amounts: ["1530.75"] }];
      const merge = action === "current" ? [2] : [];
      const token = "preview-" + fileEvents.length;
      staged = { token, index, action, rows, merge };
      return structuredClone({
        token,
        action,
        company: d.company,
        kind: d.kind,
        name: d.path.split("/").pop(),
        pages: d.count,
        rows,
        accounts: rows.length,
        affected: 1,
        old_rows: original.length,
        manual: original.length,
        pairs: 0,
        tracking: 0,
        drafts: 0,
        merge,
        warnings: merge.length ? ["旧副本已失效，合并后仅保留新版本"] : [],
      });
    }
    function commitChange({ token, reopen, merge }) {
      if (
        !staged ||
        token !== staged.token ||
        reopen !== task.closing.closed ||
        merge !== Boolean(staged.merge.length)
      )
        throw Error("预览令牌、重开或合并选择不一致");
      const { index, action, rows } = staged;
      const d = task.docs[index];
      fileEvents.push(["commit", action, reopen, merge]);
      task.closing.closed = false;
      for (const i of [index, ...staged.merge]) {
        task.source_status = task.source_status.filter((s) => s.index !== i);
        if (action === "keep" || action === "accept") {
          d.pending_replace = action === "keep";
          continue;
        }
        if (action === "restore") continue;
        versions.push({
          index: i,
          active: action === "remove" ? null : task.docs.length,
          doc: { ...task.docs[i] },
          action: action === "remove" ? "移除文件" : "替换文件",
          at: "2026-12-01 11:20:00",
          available: true,
          rows: task.rows.filter((r) => r.source === i),
          drafts: 0,
        });
        task.docs[i].selected = false;
        task.rows = task.rows.filter((r) => r.source !== i);
      }
      if (action === "restore" || action === "current") {
        const source = task.docs.length;
        if (action === "restore")
          versions.find((v) => v.index === index).active = source;
        task.docs.push({ ...d, selected: true });
        task.rows.push(
          ...rows.map((r) => ({ ...r, source, id: "new-" + source })),
        );
      }
      staged = undefined;
      return save();
    }
    function snapshot() {
      const j = task.rows[0]?.journal ?? "",
        pending = task.rows[0]?.state !== "confirmed";
      const empty = {
        manual: structuredClone(manual),
        checks: [],
        pairs: [],
        scope: {
          confirmed: false,
          total: 0,
          draft_missing: 0,
          suggestions: [],
          positions: [],
          outside_accounts: [],
        },
        gate: { issues: ["尚无原件"], continuity: [], changed: [] },
        tracking: {
          open: 0,
          unassigned: 0,
          overdue: 0,
          carried: 0,
          late: [],
          repeated: [],
          absent: [],
          suggestions: [],
        },
        export: { bank: 0, form: 0, excluded: 0, text: 0 },
      };
      if (!task.docs.length) return empty;
      const common = {
        company,
        bank: "示例银行",
        currency: "USD",
        date: "2026-11-30",
        statement: "1000",
        initial_diff: "",
        form_bank: "",
        final_diff: "",
        adjusted_book: "",
        adjusted_bank: "",
        calc_book: "",
        calc_bank: "",
        evidence: [],
        adjustments: ["0", "0", "0", "0"],
        note: "",
        forms: [],
        journal: "",
        journal_source: "",
        status: "待人工确认",
        verified: false,
      };
      if (combinedOnly) {
        const [b1, b2, form] = task.rows;
        const group = combined.groups[0],
          linked = group.confirmed;
        const pair = {
          ...common,
          bank: b1.bank,
          account: b1.account,
          date: form.date,
          forms: [form.id],
          banks: linked ? group.bank_ids : [b1.id],
          statement: linked ? "2066.25" : "1240.75",
          journal: "2066.25",
          form_bank: "2066.25",
          adjusted_bank: "2066.25",
          adjusted_book: "2066.25",
          status: linked ? "余额一致" : "待人工确认",
          reason: linked ? "合计与账面余额相符" : "请核实调节表备注",
          next_action: linked ? "done" : "review",
          combined_accounts: linked ? [b1.account, b2.account] : [],
          note: linked ? group.note : "",
          initial_diff: linked ? "0" : "",
        };
        return {
          ...empty,
          combined: structuredClone(combined),
          checks: linked
            ? [pair]
            : [
                pair,
                {
                  ...common,
                  bank: b2.bank,
                  account: b2.account,
                  statement: "",
                  date: "",
                  banks: [b2.id],
                  next_action: "review",
                  reason: "核实期初余额",
                },
              ],
        };
      }
      if (intradayOnly) {
        return {
          ...empty,
          gate: { ...empty.gate, issues: ["请先核定本月应对账清单"] },
          export: {
            ...empty.export,
            bank: intraday.filter((p) => p.bank.state === "confirmed").length,
            form: intraday.length,
          },
          checks: intraday.map(({ bank, form, agrees }) => {
            const confirmed = bank.state === "confirmed";
            return {
              ...common,
              bank: bank.bank,
              banks: [bank.id],
              forms: [form.id],
              bank_source: task.docs[0].path + " · 第 1 页",
              form_source: task.docs[1].path + " · 第 " + form.page + " 页",
              account: bank.account,
              currency: form.currency,
              statement: bank.amounts[0],
              journal: form.amounts[0],
              journal_source: "余额调节表",
              form_bank: form.amounts[1],
              adjusted_book: form.amounts[2],
              adjusted_bank: form.amounts[3],
              initial_diff: confirmed ? "0" : "",
              status: confirmed ? "余额一致" : "待人工确认",
              next_action: confirmed ? "done" : "review",
              reason: confirmed ? "余额一致" : "请核实可用余额和账期",
              intraday: confirmed
                ? null
                : {
                    available: bank.candidates[0],
                    report_date: "2026-12-01",
                    agrees,
                  },
            };
          }),
        };
      }
      if (filesOnly) {
        const eligible = task.rows.filter(
          (r) => !task.docs[r.source].pending_replace,
        );
        return {
          ...empty,
          export: {
            ...empty.export,
            bank: eligible.filter((r) => task.docs[r.source].kind === "bank")
              .length,
            form: eligible.filter((r) => task.docs[r.source].kind === "form")
              .length,
          },
          checks: task.rows.map((r) => {
            const bank = task.docs[r.source].kind === "bank";
            return {
              ...common,
              account: r.account,
              banks: bank ? [r.id] : [],
              forms: bank ? [] : [r.id],
              statement: bank ? r.amounts[0] : "",
              next_action: bank ? "journal" : "statement",
              reason: bank ? "需补录日记账" : "未匹配到银行原始对账单",
            };
          }),
        };
      }
      if (duplicateOnly) {
        const resolved = task.rows[1].state === "excluded";
        return {
          ...empty,
          gate: { ...empty.gate, issues: ["存在待核实的记录"] },
          export: {
            ...empty.export,
            bank: +resolved,
            excluded: resolved ? 2 : 1,
          },
          checks: [0, 2].map((i) => {
            const single = i === 0 && resolved;
            return {
              ...common,
              account: task.rows[i].account,
              banks: task.rows.slice(i, i + (single ? 1 : 2)).map((r) => r.id),
              statement: single ? balance : "",
              next_action: single ? "journal" : "conflict",
              reason: single
                ? "需补录日记账"
                : i
                  ? "同账户对账单余额不一致"
                  : "两份原件的余额相同，请核实重复记录",
            };
          }),
        };
      }
      if (manualOnly) {
        const statement = {
          ...common,
          date: task.rows[0].date,
          account: task.rows[0].account,
          banks: [bank_id],
          bank_source: task.docs[0].path + " · 工作表 Statement",
          statement: balance,
          next_action: "journal",
          reason: "未匹配到余额调节表",
        };
        const form = {
          ...common,
          date: dateEnd,
          bank: task.rows[1].bank,
          account: task.rows[1].account,
          banks: [],
          forms: [form_id],
          form_source: task.docs[1].path + " · 工作表 调节表",
          statement: "",
          journal_source: "余额调节表",
          journal: balance,
          form_bank: balance,
          adjusted_book: balance,
          adjusted_bank: balance,
          next_action: "statement",
          reason: "未匹配到银行原始对账单",
        };
        return {
          ...empty,
          gate: { ...empty.gate, issues: ["请先核定本月应对账清单"] },
          export: { ...empty.export, bank: memoryOnly ? 0 : 1, form: 1 },
          checks:
            manual.links[0]?.state === "linked"
              ? [
                  {
                    ...form,
                    banks: statement.banks,
                    statement: balance,
                    bank_source: statement.bank_source,
                    initial_diff: "0",
                    status: memoryOnly ? "待人工确认" : "余额一致",
                    next_action: memoryOnly ? "review" : "done",
                    reason: memoryOnly
                      ? "来源记录尚未通过复核"
                      : "企业日记账与银行对账单余额一致",
                  },
                ]
              : [statement, form],
        };
      }
      const checks = [
        {
          ...common,
          account: "000321",
          banks: ["0"],
          forms: task.docs.length === 8 ? ["7"] : [],
          journal: j,
          journal_source: j ? "手工补录" : "",
          initial_diff: j ? "-200" : "",
          next_action: pending ? "review" : j ? "form" : "journal",
          reason: pending
            ? "来源记录尚未通过复核"
            : j
              ? "余额不符，未匹配到余额调节表"
              : "需补录日记账",
        },
        {
          ...common,
          account: "000123",
          banks: ["bank-123"],
          forms: ["6"],
          journal: "1100",
          journal_source: "余额调节表",
          initial_diff: "100",
          form_bank: "1000",
          final_diff: "0",
          adjusted_book: "1000",
          adjusted_bank: "1000",
          calc_book: "1000",
          calc_bank: "1000",
          bank_source: "资料0.pdf · 第 2 页",
          form_source: "资料6.pdf · 第 1 页",
          verified: true,
          adjustments: ["0", "100", "0", "0"],
          status: "调节后相符",
          next_action: "done",
          reason: "复算相符",
        },
        ...["statement", "conflict", "done", "investigate", "adjust"].map(
          (action, n) => ({
            ...common,
            account: task.rows[n + 1].account,
            company: firm[n + 1],
            banks: [String(n + 1)],
            status:
              action === "done"
                ? "余额一致"
                : action === "investigate"
                  ? "调节不符"
                  : "待人工确认",
            next_action: action,
            reason: [
              "未匹配到银行原始对账单",
              "账号和币种存在冲突，请核对来源",
              "企业日记账与银行对账单余额一致",
              "复算后双方余额仍然不一致",
              "请先核实调节项目",
            ][n],
          }),
        ),
      ];
      checks[2].forms = ["1"];
      checks[2].banks = [];
      checks[2].statement = "";
      checks[3].forms = ["6"];
      checks[5].forms = ["6"];
      checks[6].forms = ["6"];
      const scope = {
        confirmed: task.scope.confirmed,
        total: task.scope.accounts.length,
        covered: task.scope.accounts.length,
        matched: task.scope.accounts.length,
        missing: 0,
        draft_missing: 0,
        suggestions: suggestions(),
        outside: 0,
        waived: 0,
        positions: task.scope.accounts.map(({ id }) => ({
          id,
          active: true,
          cutoff: "2026-11-30",
          bank: "已收到",
          form: "已收到",
          journal: "已收到",
          status: "调节后相符",
        })),
        outside_accounts: [],
      };
      const gate = { issues: ["请确认待处理组"], changed: [], continuity: [] };
      const tracking = {
        open: 1,
        overdue: 0,
        unassigned: 1,
        carried: 0,
        late: [],
        repeated: [],
        absent: [],
        suggestions: [
          {
            source: {
              key: "test",
              month: task.month,
              form: "6",
              location: "第 1 页",
              company,
              bank: "示例银行",
              account: "000123",
              currency: "USD",
              direction: 1,
              total: "100",
            },
            remaining: "100",
            candidates: [],
          },
        ],
      };
      const pairs = [
        {
          bank_id: "0",
          form_id: "6",
          bank_name: "示例银行",
          form_name: "示例银行",
          bank_account: "000321",
          form_account: "X0003217",
          local_account: "",
          verified_bank: "",
          remembered: false,
          state: "pending",
        },
      ];
      return {
        manual: empty.manual,
        checks,
        gate,
        scope,
        tracking,
        pairs,
        export: {
          bank: pending ? 6 : 7,
          form: task.docs.length - 6,
          excluded: 0,
          text: 0,
        },
      };
    }
    let active = null;
    let seen =
      manualOnly || duplicateOnly || filesOnly || intradayOnly || combinedOnly;
    let hasMonth = seen;
    const draft = new Map();
    if (intradayOnly)
      window.setIntradayDraft = (present) => {
        const peer = intraday[0].form;
        if (present) draft.set(peer.id, { ...peer, note: "复核中" });
        else draft.delete(peer.id);
      };
    const name = "示例集团银企对账";
    const root = "E:/对账项目/" + name;
    window.__TAURI_INTERNALS__ = {
      invoke: async (cmd, a) => {
        if (cmd === "active_project") return null;
        if (cmd === "recent_projects") return seen ? [root] : [];
        if (cmd === "open_project") {
          if (a.mode === "create" && a.name !== name)
            throw Error("项目名称错误");
          seen = true;
          active = "session-" + ++step;
          return { name, root, session: active };
        }
        if (!active || active !== a.session) throw Error("项目会话失效 " + cmd);
        if (cmd === "close_project") {
          active = null;
          return;
        }
        if (cmd === "open_location") return;
        if (cmd === "match_memory") return changeMemory(a.payload);
        if (cmd === "read_draft") return draft.get(a.record) ?? null;
        if (cmd === "write_draft") {
          draft.set(a.original.id, a.row);
          return;
        }
        if (cmd === "new_month") {
          if (a.month !== task.month) throw Error("月份错误");
          hasMonth = true;
          return structuredClone(task);
        }
        if (
          !["settings", "history", "get_task", "preview"].includes(cmd) &&
          (a.id !== task.id || a.updated !== task.updated)
        )
          throw Error("未传任务版本 " + cmd);
        switch (cmd) {
          case "settings":
            return {
              ocr: true,
              pdf: true,
              rules: { accounts: {}, dash: {} },
              db: "test.db",
            };
          case "history":
            return hasMonth
              ? [
                  {
                    id: task.id,
                    month: task.month,
                    files: task.docs.length,
                    done: task.docs.filter((d) => d.done).length,
                    ready: task.rows.filter(
                      (r) =>
                        !r.conflict.length &&
                        ["auto", "confirmed"].includes(r.state),
                    ).length,
                    total: task.rows.length,
                    updated: task.updated,
                  },
                ]
              : [];
          case "get_task":
            return structuredClone(task);
          case "source_status":
            return structuredClone(task.source_status ?? []);
          case "open_original":
            fileEvents.push(["open", a.index]);
            return;
          case "preview_change":
            return previewChange(a);
          case "commit_change":
            return commitChange(a);
          case "file_history":
            return structuredClone(versions);

          case "process_doc": {
            let d = task.docs[a.index];
            if (d.done) throw Error("已识别的文件被重复处理");
            d.done = true;
            d.count = 1;
            task.rows.push(row(a.index));
            if (a.index === 6) {
              task.docs[0].count = 2;
              task.rows.push({
                ...row(0),
                id: "bank-123",
                page: 2,
                end_page: 2,
                account: "000123",
                state: "auto",
                issues: [],
                evidence: ["第 2 页 · Closing Balance 1,000.00"],
              });
            }
            return save();
          }
          case "preview_import":
            if (!task.docs.length)
              return Array.from({ length: 7 }, (_, i) =>
                doc(i === 6 ? "form" : "bank", i),
              );
            if (a.mode !== "scan") throw Error("请扫描新增单据");
            return [
              { ...doc("form", 7), company, path: "补充/资料6.PDF" },
              {
                ...task.docs[0],
                error: "文件内容重复，已跳过",
                selected: false,
              },
            ];
          case "commit_import":
            if (!task.docs.length) {
              if (a.docs.length !== 7) throw Error("初次导入错误");
              task.docs.push(...a.docs.map((d) => ({ ...d })));
              return save();
            }
            if (
              a.docs.length !== 2 ||
              a.docs[1].selected ||
              a.docs[0].company !== company
            )
              throw Error("补充原件错误");
            task.docs.push(a.docs[0]);
            return save();
          case "workspace_snapshot":
            return snapshot();
          case "confirm_intraday":
            return confirmIntraday(a.bankIds);
          case "monthly_action":
            if (a.area === "combined") return applyCombined(a.payload);
            if (a.area === "manual") return manualAction(a.payload);
            if (a.area === "scope" && a.payload.op === "defer") {
              const { id, deferred: pause } = a.payload;
              if (
                task.scope.confirmed ||
                id !== "A" ||
                typeof pause !== "boolean" ||
                pause === deferred.has(id)
              )
                throw Error("暂缓或恢复参数错误");
              if (pause) deferred.add(id);
              else deferred.delete(id);
              return save();
            }
            if (a.area === "scope" && a.payload.op === "confirm") {
              const { include } = a.payload;
              if (
                task.scope.confirmed ||
                !Array.isArray(include) ||
                include.length !== 1 ||
                include[0] !== "A"
              )
                throw Error("核定范围应只纳入可直接核定的账户");
              const eligible = suggestions().filter(
                (s) =>
                  !s.warning && !s.deferred && include.includes(s.account.id),
              );
              if (eligible.length !== 1) throw Error("请先核实待处理账户");
              task.scope.accounts.push(...eligible.map((s) => s.account));
              task.scope.confirmed = true;
              task.scope.confirmed_at = "2026-12-01 10:00:00";
              return save();
            }
            throw Error(a.area);
          case "preview":
            if (intradayOnly)
              return {
                text: [
                  "Intra Day Account Summary Report",
                  "Report Date/Time: 12/01/2026 08:35:35 AM",
                  ...task.rows
                    .filter((r) => r.source === a.index && r.page === a.page)
                    .flatMap((r) => r.evidence),
                ].join("\n"),
              };
            if (manualOnly || duplicateOnly || combinedOnly)
              return { text: task.rows[a.index].evidence.join("\n") };
            return { text: "账号\t000321\n余额\t1000.00" };
          case "review":
            if (duplicateOnly) return duplicateReview(a);
            task.rows[a.row.source] = { ...a.row, state: "confirmed" };
            return save();
          case "supplement":
            if (
              a.record !== "0" ||
              a.values.join(",") !== "800,测试账簿,已核实"
            )
              throw Error("补录参数错误");
            task.rows[0].journal = a.values[0];
            return save();
          case "export_checks":
            return "CHECKS.xlsx";
          case "export_excel":
            if (
              a.partial !==
              (filesOnly
                ? task.docs.some((d) => d.pending_replace)
                : task.rows[0].state === "pending")
            )
              throw Error("导出范围错误");
            return "BALANCES.xlsx";
          default:
            throw Error(cmd);
        }
      },
    };
  });
  await page.goto("http://bankdesk.test/");
  const click = async (text) =>
    page.getByText(text, { exact: true }).first().click();
  const nav = async (name) => {
    if (
      [
        "文件清单",
        "银行对账单",
        "余额调节表",
        "应对账清单",
        "月结与版本",
        "补件清单",
        "核对长短账号",
      ].includes(name)
    )
      await page
        .locator("nav .navItem")
        .filter({ hasText: "单据与档案" })
        .click();
    if (name === "月份记录" || name === "匹配记忆")
      await page.locator("nav .navItem").filter({ hasText: "管理" }).click();
    await page.locator("nav button").filter({ hasText: name }).click();
  };
  const success = async (name) => {
    await page.getByText(name, { exact: true }).waitFor();
    await page.locator(".exportResult").getByText("所在文件夹").click();
    await page.locator(".exportResult").getByText("打开文件").click();
    await page.locator(".ant-modal-confirm-btns button").last().click();
    await page.locator(".ant-modal-confirm").waitFor({ state: "hidden" });
  };
  const close = async () => {
    await page.getByLabel("返回对账列表").click();
    await page.locator(".checkDetail").waitFor({ state: "hidden" });
  };
  await page.getByText("暂无最近项目").waitFor();
  await capture("welcome");
  await click("新建项目");
  await page.getByLabel("项目名称").fill("示例集团银企对账");
  await click("选择保存位置");
  await page.locator(".projectFirst").waitFor();
  await capture("emptyproject");
  await click("新建月份");
  await page.getByLabel("对账月份").fill("2026-11");
  await click("创建月份");
  await page.getByText("导入资料", { exact: true }).first().waitFor();
  await page.locator(".ant-modal").first().waitFor({ state: "hidden" });
  await capture("emptymonth");
  await click("导入资料");
  await page.locator(".choice").first().click();
  await page.getByText("加入并识别").waitFor();
  await capture("import");
  await click("加入并识别");
  await page.locator(".companyToggle").waitFor();
  await page
    .locator(".ant-message")
    .waitFor({ state: "hidden", timeout: 5500 })
    .catch(() => {});
  await capture("overview");
  await click("查看全部");
  assert((await page.locator(".todos button").count()) > 3);
  await page.locator(".backlog").getByText("收起").click();
  assert.equal(await page.locator(".todos button").count(), 3);
  await nav("核对长短账号");
  await page.locator(".pairDetail").waitFor();
  await capture("pairing");
  await nav("未达跟踪");
  await page.getByLabel("搜索未达事项").waitFor();
  await capture("tracking");
  await nav("月结与版本");
  await page.locator(".monthLink").first().waitFor();
  assert(await page.getByRole("button", { name: "完成本月核对" }).isDisabled());
  await nav("补件清单");
  await page.getByRole("button", { name: "复制脱敏摘要" }).waitFor();
  await nav("应对账清单");
  await page.locator(".scopePage").waitFor();
  const autoRows = page.locator(".autoRegister .draftRow");
  await autoRows.first().waitFor();
  assert.equal(await page.getByRole("button", { name: /生成候选/ }).count(), 0);
  assert.equal(await autoRows.count(), 2);
  await autoRows.filter({ hasText: "原件待复核" }).waitFor();
  await capture("scope");
  const draftA = autoRows.filter({ hasText: "000123" });
  const defer = draftA.getByRole("button", { name: /暂\s*缓/ });
  await defer.click();
  const resume = draftA.getByRole("button", { name: /恢\s*复/ });
  await resume.waitFor();
  assert.deepEqual(
    (await page.evaluate(() => window.readTestScope())).deferred,
    ["A"],
  );
  await resume.click();
  await defer.waitFor();
  assert.deepEqual(await page.evaluate(() => window.readTestScope()), {
    confirmed: false,
    accounts: [],
    candidates: ["A", "B"],
    deferred: [],
  });
  await nav("月度工作台");
  await page.locator(".companyToggle").click();
  await page.locator(".switcher button").nth(1).click();
  await page.locator(".companies tbody tr").first().getByRole("button").click();
  await page.getByLabel("文件所属子公司").waitFor();
  assert.notEqual(await page.getByLabel("文件所属子公司").inputValue(), "");
  await nav("月度工作台");
  await page.locator(".companyToggle").click();
  for (const width of [1366, 1050]) {
    await page.setViewportSize({ width, height: width === 1050 ? 640 : 768 });
    await capture("width" + width);
    console.log(
      "layout",
      await page.evaluate(() => [
        document.body.scrollWidth,
        window.innerWidth,
        document.querySelector(".companies .scroll").scrollWidth,
        document.querySelector(".companies .scroll").clientWidth,
      ]),
    );
    assert(
      await page.evaluate(
        () =>
          document.body.scrollWidth <= window.innerWidth &&
          document.querySelector(".companies .scroll").scrollWidth <=
            document.querySelector(".companies .scroll").clientWidth + 1,
      ),
    );
  }
  await click("导出 Excel");
  assert(await page.getByText("仅导出已通过记录").isDisabled());
  await page.locator(".ack input").check();
  await click("仅导出已通过记录");
  await success("BALANCES.xlsx");
  await nav("账户核对");
  await page.getByLabel("待处理事项").selectOption("review");
  assert.equal(await page.locator(".checks tbody tr").count(), 1);
  await page.getByLabel("对账搜索").fill("0321");
  await click("来源记录尚未通过复核");
  await page.locator(".sourceLink").first().click();
  await page.locator(".grid").waitFor();
  for (let w of [1366, 1050]) {
    await page.setViewportSize({ width: w, height: 640 });
    assert(
      await page.evaluate(
        () =>
          document.body.scrollWidth <= window.innerWidth &&
          document.querySelector("footer").scrollWidth <=
            document.querySelector("footer").clientWidth,
      ),
    );
  }
  await capture("review");
  await click("确认并继续");
  await page.getByText("需补录日记账", { exact: false }).first().waitFor();
  await page.getByLabel("手工日记账余额").fill("800");
  await page.getByLabel("日记账来源").fill("测试账簿");
  await page.getByLabel("复核意见").fill("已核实");
  await click("保存并对账");
  await page
    .locator(".checkDetail .notice")
    .filter({ hasText: "余额不符" })
    .waitFor();
  await close();
  assert.equal(await page.getByLabel("对账搜索").inputValue(), "0321");
  assert.equal(await page.getByLabel("待处理事项").inputValue(), "review");
  await click("重置");
  await page.setViewportSize({ width: 1366, height: 768 });
  await capture("checks");
  await click("复算相符");
  await page.getByText("核实四项并重新对账").waitFor();
  assert.equal(await page.locator(".sourceLink").count(), 2);
  if (screenshots) {
    // Keep the pointer off temporary messages so hover does not pause their timer.
    await page.mouse.move(1, 1);
    await page
      .locator(".ant-message-notice")
      .first()
      .waitFor({ state: "hidden", timeout: 16000 });
    await page.setViewportSize({ width: 1440, height: 920 });
  }
  await capture("detail");
  await close();
  await click("导出 Excel");
  await click("导出全部对账结果");
  await success("CHECKS.xlsx");
  await nav("余额调节表");
  await page.locator("tbody tr").first().click();
  await page
    .locator(".review")
    .getByText("企业账面", { exact: true })
    .first()
    .waitFor();
  await click("返回余额调节表");
  await click("导出 Excel");
  await click("导出月末余额");
  await success("BALANCES.xlsx");
  await click("查结果");
  await page.getByText("核实四项并重新对账").waitFor();
  await close();
  await nav("月度工作台");
  await click("扫描新增");
  await page.getByText("加入并识别").waitFor();
  const join = page.getByRole("button", { name: "加入并识别" });
  await page.getByText("文件同名，内容不同").waitFor();
  assert(await join.isDisabled());
  const keepVersions = page.getByLabel(/保留不同版本/);
  await keepVersions.check();
  assert(await join.isEnabled());
  const firmInput = page.getByLabel("导入子公司").first();
  await firmInput.fill("另一公司");
  assert(await join.isEnabled());
  assert.equal(await keepVersions.count(), 0);
  await firmInput.fill("示例一公司");
  assert(await join.isDisabled());
  await keepVersions.check();
  assert(
    await page
      .locator(".ant-modal tbody input[type=checkbox]")
      .last()
      .isDisabled(),
  );
  await click("加入并识别");
  await page.getByText(/8 份原件/).waitFor();
  await nav("月份记录");
  await click("打开月份");
  await page.locator(".overview").waitFor();
  await nav("应对账清单");
  await draftA.waitFor();
  await click("核定本月范围");
  await click("确认核定");
  await page
    .locator(".scopePage")
    .getByRole("button", { name: "更正范围" })
    .waitFor();
  assert.deepEqual(await page.evaluate(() => window.readTestScope()), {
    confirmed: true,
    accounts: ["A"],
    candidates: ["B"],
    deferred: [],
  });
  await nav("月度工作台");
  await page.locator(".overview").waitFor();
  await page.getByLabel("项目菜单").click();
  await click("关闭项目");
  await page.locator(".recentList button").first().waitFor();
  if (screenshots)
    await page
      .locator(".ant-message-notice")
      .first()
      .waitFor({ state: "hidden" });
  await capture("recent");
  await page.locator(".recentList button").first().click();
  await page.locator(".overview").waitFor();
  await page.getByLabel("项目菜单").click();
  await click("切换项目");
  await page
    .locator(".projectSwitcher")
    .getByText("打开项目", { exact: true })
    .click();
  await page.locator(".overview").waitFor();

  // Re-open a clean synthetic project so the extra source pair can never
  // change the record counts, candidate IDs or exports in the main workflow.
  await page.setViewportSize({ width: 1440, height: 920 });
  await page.goto("http://bankdesk.test/?manual=1");
  await page.locator(".recentList button").first().click();
  await page.locator(".overview").waitFor();
  await nav("账户核对");
  const board = page.locator(".manualMatch");
  const resultRows = page.locator(".checks tbody tr");
  const openManual = async (tab) => {
    await page
      .locator(".checks")
      .getByRole("button", { name: /手工匹配/ })
      .first()
      .click();
    await board.waitFor();
    if (tab) await board.getByRole("button", { name: tab }).click();
  };
  const verifyResults = async (state) => {
    await board.waitFor({ state: "hidden" });
    await resultRows.first().waitFor();
    const linked = state === "linked";
    assert.deepEqual(await page.evaluate(() => window.readTestManual()), {
      state,
      accounts: [linked ? "0012345678" : "GH0012345678", "0012345678"],
      recommendations: state === "pending" ? 1 : 0,
    });
    assert.equal(await resultRows.count(), linked ? 1 : 2);
    if (linked)
      await resultRows.getByText("余额一致", { exact: true }).waitFor();
    else await resultRows.filter({ hasText: "GH0012345678" }).waitFor();
  };
  await verifyResults("pending");
  await resultRows.filter({ hasText: "GH0012345678" }).click();
  await page
    .locator(".checkDetail")
    .getByRole("button", { name: "手工匹配" })
    .click();
  await board.waitFor();
  await board.getByRole("button", { name: "返回账户核对" }).click();
  await page.getByRole("button", { name: "返回对账列表" }).click();
  await openManual();
  await board
    .locator(".viewer")
    .filter({ hasText: "Closing Balance" })
    .waitFor();
  await board
    .locator(".viewer")
    .filter({ hasText: "企业日记账余额" })
    .waitFor();
  const originalAccounts = board.locator(".mmMeta strong");
  assert.deepEqual(await originalAccounts.allTextContents(), [
    "GH0012345678",
    "0012345678",
  ]);
  const input = (name) => board.getByLabel(name, { exact: true });
  const account = input("本地收付款账号");
  assert.equal(await account.inputValue(), "");
  assert.equal(await input("银行名称").inputValue(), "示例银行");
  assert.equal(await input("币种").inputValue(), "USD");
  assert.equal(await input("截止日期").inputValue(), "2026-11-30");
  const confirmMatch = board.getByRole("button", { name: "确认匹配" });
  const verified = input("已核实两份原件属于同一账户");
  const period = input("已核实账期和截止日期");
  const rememberMatch = board.getByRole("checkbox", { name: /记住本次匹配/ });
  assert(await rememberMatch.isChecked());
  assert(await confirmMatch.isDisabled());
  await account.fill("0012345678");
  await verified.check();
  await period.check();
  assert(await confirmMatch.isDisabled(), "账号不同时必须填写匹配依据");
  const note = "银行回函已核实本地账户及账期";
  await input("核实说明").fill(note);
  assert(await confirmMatch.isEnabled());
  await account.fill("0012345679");
  assert(
    !(await verified.isChecked()) && !(await period.isChecked()),
    "更正账号后应重新核实",
  );
  await account.fill("0012345678");
  await verified.check();
  assert(await confirmMatch.isDisabled());
  await period.check();
  assert(await confirmMatch.isEnabled());
  await capture("manual");
  await page.setViewportSize({ width: 1050, height: 660 });
  await capture("manual1050");
  assert(await board.evaluate((el) => el.scrollWidth <= el.clientWidth + 1));
  await page.setViewportSize({ width: 1440, height: 920 });
  await confirmMatch.click();
  await verifyResults("linked");
  await resultRows.getByText("已手工匹配").waitFor();
  await openManual(/已匹配\s*1/);
  await board.getByText(note, { exact: true }).waitFor();
  assert.deepEqual(await originalAccounts.allTextContents(), [
    "GH0012345678",
    "0012345678",
  ]);
  await board.getByRole("button", { name: "解除匹配" }).click();
  await page.getByRole("button", { name: "确认解除" }).click();
  await verifyResults("pending");
  await openManual();
  await board.getByRole("button", { name: "暂不处理" }).click();
  await verifyResults("deferred");
  await openManual(/已暂缓\s*1/);
  await board.getByRole("button", { name: "恢复处理" }).click();
  await verifyResults("pending");

  // Only identity can be suggested from last month. The period, balances,
  // and outstanding review status must still come from December.
  await page.goto("http://bankdesk.test/?memory=1");
  await page.locator(".recentList button").first().click();
  await page.locator(".overview").waitFor();
  await nav("账户核对");
  await openManual();
  const readMemory = () => page.evaluate(() => window.readTestMemory());
  await board
    .locator(".mmHints")
    .filter({ hasText: "2026-11" })
    .first()
    .waitFor();
  await board
    .locator(".viewer")
    .filter({ hasText: "Opening Balance" })
    .waitFor();
  await board
    .locator(".viewer")
    .filter({ hasText: "企业日记账余额" })
    .waitFor();
  assert.deepEqual(await originalAccounts.allTextContents(), [
    "账号待核实",
    "0012345678",
  ]);
  assert.equal(await account.inputValue(), "0012345678");
  assert.equal(await input("银行名称").inputValue(), "示例银行海港支行");
  assert.equal(await input("截止日期").inputValue(), "2026-12-31");
  assert.equal(
    await board.locator(".mmMeta b").filter({ hasText: "15,640.80" }).count(),
    2,
  );
  assert(await rememberMatch.isChecked());
  assert(!(await verified.isChecked()) && !(await period.isChecked()));
  assert(await confirmMatch.isDisabled());
  assert.deepEqual((await readMemory()).rows[0], [
    "",
    "",
    "15640.80",
    "pending",
  ]);
  await capture("memory");
  await rememberMatch.uncheck();
  await input("核实说明").fill(note);
  await verified.check();
  assert(await confirmMatch.isDisabled());
  await period.check();
  await confirmMatch.click();
  await resultRows.getByText("已手工匹配").waitFor();
  const saved = await readMemory();
  assert.equal(saved.remembered, 0);
  assert.deepEqual(saved.rows[0], [
    "0012345678",
    "2026-12-31",
    "15640.80",
    "pending",
  ]);
  await openManual(/已匹配\s*1/);
  await board.getByRole("button", { name: "保存为记忆" }).click();
  await resultRows.getByText("已手工匹配").waitFor();
  assert.equal((await readMemory()).remembered, 1);
  await openManual(/已匹配\s*1/);
  await board
    .getByText(/已记住/)
    .first()
    .waitFor();
  await board.getByRole("button", { name: "返回账户核对" }).click();
  await nav("匹配记忆");
  const admin = page.locator(".matchMemory");
  const memoryRows = admin.locator("tr[data-rule]");
  const prior = memoryRows.filter({ hasText: "0012345678" });
  const ruleSearch = admin.getByLabel("搜索匹配记忆");
  await prior.waitFor();
  if (screenshots) {
    await page.mouse.move(1, 1);
    await page
      .locator(".ant-message-notice")
      .first()
      .waitFor({ state: "hidden", timeout: 16000 });
  }
  await capture("memory-admin");
  await ruleSearch.fill("0012345678");
  assert.equal(await memoryRows.count(), 1);
  await ruleSearch.clear();
  const modal = page.locator(".ant-modal:visible");
  const submitRule = async (name) => {
    await modal.getByRole("button", { name, exact: true }).click();
    await modal.waitFor({ state: "hidden" });
  };
  const managePrior = async (name) =>
    prior.getByRole("button", { name, exact: true }).click();
  await managePrior("停用");
  await submitRule("确认停用");
  await managePrior("启用");
  await submitRule("确认启用");
  await managePrior("编辑");
  await modal.getByLabel("银行名称").fill("示例银行港区支行");
  await modal.getByLabel("本地收付款账号").fill("0012345600");
  await submitRule("保存修改");
  const editedRule = memoryRows
    .filter({ hasText: "0012345600" })
    .filter({ hasText: "示例银行港区支行" });
  await editedRule.waitFor();
  await admin.getByRole("button", { name: "从历史匹配导入" }).click();
  await modal.locator('tr[data-source] input[type="checkbox"]').first().check();
  await submitRule("确认导入");
  await memoryRows.filter({ hasText: "0023456700" }).waitFor();
  await editedRule.getByRole("button", { name: "删除", exact: true }).click();
  await submitRule("确认删除");
  await editedRule.waitFor({ state: "hidden" });
  const managed = await readMemory();
  assert.deepEqual(managed.operations, [
    "disable",
    "enable",
    "edit",
    "import",
    "delete",
  ]);
  assert(!managed.accounts.includes("0012345600"));
  assert.deepEqual(
    managed.rows,
    saved.rows,
    "规则调整不能改变已匹配月份的原件信息",
  );

  await page.goto("http://bankdesk.test/?duplicates=1");
  await page.locator(".recentList button").first().click();
  await page.locator(".overview").waitFor();
  await nav("账户核对");
  const duplicates = () => page.evaluate(() => window.readTestDuplicates());
  const review = page.locator(".review");
  const detailSources = page.locator(".checkDetail .sourceLink");
  const merge = review.getByRole("button", { name: "合并重复记录" });
  await resultRows.filter({ hasText: "0012345678" }).click();
  await detailSources.first().waitFor();
  assert.equal(
    await detailSources.count(),
    2,
    "同页已去重的记录不得再计入对账",
  );
  assert.equal(
    await detailSources.getByText("重复记录", { exact: true }).count(),
    2,
  );
  await detailSources.filter({ hasText: "月末对账单" }).click();
  await merge.waitFor();
  await review.getByText("已自动去重 1 条同页记录").waitFor();
  await review
    .locator(".viewer")
    .filter({ hasText: "Closing Balance" })
    .nth(1)
    .waitFor();
  await capture("duplicate");
  await merge.click();
  const dialog = page.locator(".ant-modal-confirm");
  await dialog
    .getByText(/月末对账单/)
    .first()
    .waitFor();
  await dialog
    .getByText(/网银流水/)
    .first()
    .waitFor();
  assert.deepEqual(await duplicates(), {
    calls: [],
    excluded: ["manual:copy"],
  });
  await dialog.getByRole("button", { name: "保留当前并合并" }).click();
  await dialog.waitFor({ state: "hidden" });
  await detailSources.filter({ hasText: "月末对账单" }).waitFor();
  assert.equal(await detailSources.count(), 1);
  assert.deepEqual(await duplicates(), {
    calls: ["choose"],
    excluded: ["statement-1", "manual:copy"],
  });
  await close();

  await nav("银行对账单");
  await page.getByLabel("筛选状态").selectOption("excluded");
  const excludedRows = page.locator(".records tbody tr");
  assert.equal(await excludedRows.count(), 2);
  await excludedRows.getByText("同页去重", { exact: true }).click();
  await review.getByRole("button", { name: /恢\s*复/ }).waitFor();
  await click("返回银行对账单");
  await nav("账户核对");
  await resultRows.filter({ hasText: "0012345699" }).click();
  await detailSources.first().waitFor();
  assert.equal(
    await detailSources.getByText("余额冲突", { exact: true }).count(),
    2,
  );
  await detailSources.filter({ hasText: "美元对账单" }).click();
  await review.getByRole("button", { name: "仅保留当前记录" }).waitFor();
  assert.equal(await merge.count(), 0, "差一分也不得显示重复合并");

  const addRecord = review.getByRole("button", {
    name: "新增记录",
    exact: true,
  });
  await addRecord.dblclick();
  await dialog
    .locator(".ant-modal-confirm-title")
    .filter({ hasText: "本页已有记录，仍要新增吗？" })
    .waitFor();
  assert.equal(await dialog.count(), 1, "连续点击只能打开一个新增确认框");
  await dialog.getByRole("button", { name: "返回复核" }).click();
  await dialog.waitFor({ state: "hidden" });
  assert.deepEqual((await duplicates()).calls, ["choose"], "取消新增不应落库");
  await addRecord.click();
  await dialog.getByRole("button", { name: "继续新增" }).click();
  await review.locator(".rvInspectorTitle .tag.draft").waitFor();
  assert.deepEqual((await duplicates()).calls, ["choose", "add"]);

  // The project was already closed when two originals changed on disk.
  await page.goto("http://bankdesk.test/?files=1");
  await page.locator(".recentList button").first().click();
  await page.locator(".overview").waitFor();
  await nav("文件清单");
  const fileState = () => page.evaluate(() => window.readTestFiles());
  const fileRows = page.locator(".fileList tbody tr");
  const fileRow = (name) => fileRows.filter({ hasText: name });
  const original = fileRow("月末美元对账单.pdf");
  const changed = fileRow("结算户流水.pdf");
  const missing = fileRow("结算户旧副本.pdf");
  const formRow = fileRow("外币余额调节表.xlsx");
  const actionButton = (area, name) =>
    area.getByRole("button", { name, exact: true });
  const menu = page.locator(".ant-dropdown:visible");
  const openFileMenu = async () => {
    await actionButton(original, "更多").click();
    await menu.getByText("查看原件", { exact: true }).waitFor();
  };
  const captureDialog = async (stage) => {
    if (!screenshots) return;
    await page.mouse.move(1, 1);
    await modal.first().waitFor({ state: "visible" });
    await modal.first().evaluate(async (element) => {
      await new Promise((resolve) =>
        requestAnimationFrame(() => requestAnimationFrame(resolve)),
      );
      await Promise.allSettled(
        element.getAnimations().map((animation) => animation.finished),
      );
    });
    await page
      .locator(".ant-message-notice:visible")
      .first()
      .waitFor({ state: "hidden", timeout: 12000 });
    await capture(stage);
  };
  const confirmFile = async (name, required) => {
    const submit = actionButton(modal, name);
    await submit.waitFor();
    if (required) {
      assert(await submit.isDisabled(), "必须先确认重开或合并");
      await modal.getByLabel(required).check();
    }
    await submit.click();
    await modal.first().waitFor({ state: "hidden" });
  };
  await actionButton(missing, "重新关联原件").waitFor();
  await actionButton(changed, "使用新版本").waitFor();
  assert.equal(await fileRows.count(), 4);
  await click("导出 Excel");
  await modal.getByText("导出前需核实原件").waitFor();
  await actionButton(modal, "前往文件清单").click();
  await modal.waitFor({ state: "hidden" });
  await openFileMenu();
  for (const name of ["重新识别", "重新关联原件", "历史版本", "移除文件"])
    await menu.getByText(name, { exact: true }).waitFor();
  await capture("files");
  await menu.getByText("查看原件").click();
  await menu.waitFor({ state: "hidden" });
  await openFileMenu();
  await menu.getByText("替换文件").click();
  await page.getByText(/未识别到账户或余额.*旧记录已保留/).waitFor();
  await menu.waitFor({ state: "hidden" });
  assert.deepEqual(await fileState(), {
    events: [
      ["open", 0],
      ["replace", 0],
    ],
    active: [0, 1, 2, 3],
    closed: true,
    statuses: 3,
  });
  assert.equal(await modal.count(), 0);
  await openFileMenu();
  await menu.getByText("移除文件").click();
  await confirmFile("确认移除", /重开本月/);
  await original.waitFor({ state: "detached" });
  assert.equal(await fileRows.count(), 3);
  assert.equal((await fileState()).closed, false);

  await actionButton(page, "历史版本").click();
  await modal
    .getByText(/月末美元对账单/)
    .first()
    .waitFor();
  await actionButton(modal, "查看记录").click();
  await modal
    .getByText(/000321/)
    .first()
    .waitFor();
  await captureDialog("file-history");
  await actionButton(modal, "恢复此版本").click();
  await confirmFile("确认恢复");
  await original.waitFor();
  assert.equal(await original.count(), 1, "历史槽位不可在文件清单重复显示");
  assert.deepEqual((await fileState()).active, [1, 2, 3, 4]);

  await actionButton(formRow, "保留原版本").click();
  await confirmFile("保留原版本");
  await formRow.getByText("待换新", { exact: true }).waitFor();
  await actionButton(formRow, "替换文件").waitFor();
  await actionButton(changed, "使用新版本").click();
  await modal
    .getByText(/1,530\.75/)
    .first()
    .waitFor();
  await modal.getByLabel(/合并重复文件/).waitFor();
  await captureDialog("file-change");
  await confirmFile("确认替换", /合并重复文件/);
  await missing.waitFor({ state: "detached" });
  assert.equal(await fileRows.count(), 3);
  assert.equal(await changed.count(), 1);

  // Once the other source issues are gone, the retained version still
  // prevents final exports. Only the two active statements are eligible.
  await click("导出 Excel");
  await modal
    .getByText(/银行对账单\s*2\s*条，银行余额调节表\s*0\s*条/)
    .waitFor();
  assert(await actionButton(modal, "仅导出已通过记录").isDisabled());
  assert.equal(await actionButton(modal, "导出月末余额").count(), 0);
  assert.equal(await actionButton(modal, "导出全部对账结果").count(), 0);
  await actionButton(modal, "导出初核报告").click();
  await success("CHECKS.xlsx");
  await click("导出 Excel");
  await modal.locator(".ack input").check();
  await actionButton(modal, "仅导出已通过记录").click();
  await success("BALANCES.xlsx");
  await actionButton(formRow, "继续使用旧版").click();
  await confirmFile("继续使用旧版");
  assert.equal(await formRow.getByText("待换新", { exact: true }).count(), 0);
  assert.deepEqual(await fileState(), {
    events: [
      ["open", 0],
      ["replace", 0],
      ["remove", 0],
      ["commit", "remove", true, false],
      ["restore", 0],
      ["commit", "restore", false, false],
      ["keep", 3],
      ["commit", "keep", false, false],
      ["current", 1],
      ["commit", "current", false, true],
      ["accept", 3],
      ["commit", "accept", false, false],
    ],
    active: [3, 4, 5],
    closed: false,
    statuses: 0,
  });

  // Same-page accounts are paired independently. Available balances remain
  // proposals until the reviewer explicitly attests to the month-end basis.
  const intradayState = () => page.evaluate(() => window.readTestIntraday());
  const intradayPanel = review.locator(".rvIntraday");
  const openIntraday = async (account) => {
    await resultRows.filter({ hasText: account }).click();
    await actionButton(page.locator(".checkDetail"), "复核可用余额").click();
    await intradayPanel.waitFor();
    await review
      .locator(".grid")
      .getByText("Intra Day Account Summary Report")
      .waitFor();
  };
  await page.setViewportSize({ width: 1366, height: 768 });
  for (const difference of [false, true]) {
    await page.goto(
      "http://bankdesk.test/?intraday=1" + (difference ? "&difference=1" : ""),
    );
    await page.locator(".recentList button").first().click();
    await page.locator(".overview").waitFor();
    await nav("账户核对");
    await resultRows.first().waitFor();
    assert.equal(await resultRows.count(), 3);
    for (const [account, currency, amount] of [
      ["0000000000001", "USD", "1,240.75"],
      ["0000000000002", "GHS", "63,000.00"],
      ["0000000000003", "USD", "825.50"],
    ]) {
      const record = resultRows.filter({ hasText: account });
      assert.equal(await record.count(), 1);
      const content = await record.innerText();
      for (const expected of [
        currency,
        amount,
        "已按账号配对",
        "可用余额候选",
        "待人工确认",
      ])
        assert(content.includes(expected), account + " 应显示 " + expected);
    }
    if (!difference) await capture("ecobank-checks");
    // Start at the second row so that the command cannot just take the
    // current row and the following ones or use the form's page order.
    await openIntraday("0000000000002");
    const applyOne = actionButton(intradayPanel, "带入本条候选");
    await applyOne.waitFor();
    const amountInput = review.locator(".rvSingleAmount input");
    assert.equal(await amountInput.inputValue(), "");
    const ids = difference ? ["eco-0", "eco-1"] : ["eco-0", "eco-1", "eco-2"];
    const batch = actionButton(intradayPanel, `核实本页 ${ids.length} 户`);
    await batch.waitFor();
    const accept = actionButton(modal, `确认采用 ${ids.length} 户`);
    if (!difference) {
      await capture("ecobank-review");
      // Even an unsaved form from another account on the same page
      // must block this confirmation, without writing any bank amounts.
      await page.evaluate(() => window.setIntradayDraft(true));
      await batch.click();
      await modal.getByText(/存在未提交的复核草稿/).waitFor();
      assert(await accept.isDisabled());
      await actionButton(modal, "返回核实").click();
      await modal.waitFor({ state: "hidden" });
      await page.evaluate(() => window.setIntradayDraft(false));
    }
    await batch.click();
    await modal.getByText("确认本页可用余额", { exact: true }).waitFor();
    const candidates = modal.locator(".intradayConfirm tbody tr");
    assert.equal(await candidates.count(), ids.length);
    assert.equal(
      await candidates.filter({ hasText: "0000000000003" }).count(),
      difference ? 0 : 1,
      "金额不一致的账户不能混入批量确认",
    );
    assert.deepEqual(
      await candidates.locator("td:last-child").allTextContents(),
      ["第 3 页", "第 1 页", "第 2 页"].slice(0, ids.length),
    );
    const evidence = modal.getByRole("checkbox", { name: /我已核实/ });
    assert(!(await evidence.isChecked()));
    assert(await accept.isDisabled());
    assert.deepEqual((await intradayState()).batches, []);
    await evidence.check();
    assert(await accept.isEnabled());
    if (!difference) {
      await captureDialog("ecobank-confirm");
      const third = modal.getByRole("checkbox", {
        name: /选择账号 0000000000003/,
      });
      await third.uncheck();
      assert(!(await evidence.isChecked()));
      assert(await actionButton(modal, "确认采用 2 户").isDisabled());
      await third.check();
      await evidence.check();
    }
    await accept.click();
    await modal.waitFor({ state: "hidden" });
    await page
      .locator(".checkDetail")
      .getByText("余额一致", { exact: true })
      .first()
      .waitFor();
    assert.deepEqual(await intradayState(), {
      batches: [ids],
      pending: difference ? ["eco-2"] : [],
    });
    await close();
    assert.equal(
      await resultRows.locator(".tag").filter({ hasText: "余额一致" }).count(),
      ids.length,
    );
    if (difference) {
      await openIntraday("0000000000003");
      assert.equal(await intradayPanel.getByText(/核实本页/).count(), 0);
      await applyOne.click();
      assert.equal(
        await amountInput.inputValue(),
        "825.50",
        "候选必须取自银行原件",
      );
      assert.equal(
        await review.getByLabel("币种", { exact: true }).inputValue(),
        "USD",
      );
      assert.equal(
        await review.getByLabel("截止日期", { exact: true }).inputValue(),
        "2026-11-30",
      );
      assert.deepEqual((await intradayState()).pending, ["eco-2"]);
    }
  }
  // An earlier period may use a later identity recommendation but keeps
  // its own statement amounts, cutoff and verification gates.
  await page.goto("http://bankdesk.test/?memory=1&earlier=1");
  await page.locator(".recentList button").first().click();
  await page.locator(".overview").waitFor();
  await nav("账户核对");
  await openManual();
  await board
    .locator(".mmHints")
    .filter({ hasText: "2027-01" })
    .first()
    .waitFor();
  assert.equal(await account.inputValue(), "0012345678");
  assert.equal(await input("截止日期").inputValue(), "2026-12-31");
  assert(await confirmMatch.isDisabled());

  const cb = page.locator(".combineView");
  const cbButton = (name) => actionButton(cb, name);
  const startCombined = async (suffix = "") => {
    await page.goto("http://bankdesk.test/?combined=1" + suffix);
    await page.locator(".recentList button").first().click();
    await page.locator(".overview").waitFor();
    await nav("账户核对");
    await resultRows.first().waitFor();
    await page
      .locator(".checks")
      .getByRole("button", { name: /合并对账/ })
      .click();
    await cb.locator(".grid").getByText("银行余额调节表").waitFor();
  };
  await startCombined();
  const openingCheck = cb.getByRole("checkbox", {
    name: /已核实标注的期初余额/,
  });
  const contentsCheck = cb.getByRole("checkbox", { name: /已核实所选账户/ });
  const cbSubmit = cbButton("确认合并");
  assert.equal(await cb.locator(".cbScroll tbody tr").count(), 2);
  assert.deepEqual(await cb.locator(".cbAmounts strong").allTextContents(), [
    "2,066.25",
    "2,066.25",
    "0",
  ]);
  assert(await cbSubmit.isDisabled());
  await capture("combined");
  await cbButton("查看001234560002对账单").click();
  await cb.locator(".grid").getByText("Opening Ledger").waitFor();
  await contentsCheck.check();
  assert(await cbSubmit.isDisabled());
  await openingCheck.check();
  assert(await cbSubmit.isEnabled());
  await cbSubmit.click();
  await actionButton(page.locator(".checkDetail"), "查看合并").waitFor();
  assert.equal(await detailSources.count(), 3);
  await close();
  await page.getByLabel("对账搜索").fill("001234560002");
  assert.equal(await resultRows.count(), 1);
  await resultRows.first().click();
  await actionButton(page.locator(".checkDetail"), "查看合并").click();
  await cbButton("解除合并").click();
  await page
    .locator(".ant-modal-confirm")
    .getByRole("button", { name: "确认解除" })
    .click();
  await actionButton(page.locator(".checkDetail"), "核实合并建议").waitFor();
  assert.deepEqual(await page.evaluate(() => window.readCombined()), [
    "link",
    "undo",
  ]);
  await actionButton(page.locator(".checkDetail"), "核实合并建议").click();
  await cbButton("手工合并").click();
  assert.equal(
    await cb.locator(".cbScroll tbody tr").count(),
    2,
    "不可选其他公司同币种的银行账户",
  );
  assert(await cbSubmit.isDisabled());
  await cb.getByRole("checkbox", { name: "选择账号 001234560002" }).check();
  await cb
    .getByRole("textbox", { name: "合并依据" })
    .fill("已核实银行合并说明");
  await contentsCheck.check();
  await openingCheck.check();
  assert(await cbSubmit.isEnabled());
  await cb.getByRole("checkbox", { name: "选择账号 001234560001" }).uncheck();
  assert(await cbSubmit.isDisabled());
  assert(!(await contentsCheck.isChecked()));
  await startCombined("&warning=1");
  assert(await cbSubmit.isDisabled());
  assert(await contentsCheck.isDisabled());
  await startCombined("&closed=1");
  assert(await cbSubmit.isDisabled());
  assert(await openingCheck.isDisabled());
  assert.deepEqual(errors, []);
  console.log("UI smoke passed");
} finally {
  await browser.close();
}

import { useState } from "react";
import { createRoot } from "react-dom/client";
import { App, Button, ConfigProvider, Skeleton } from "antd";
import zhCN from "antd/locale/zh_CN";
import { ShieldCheck } from "lucide-react";
import { Mark, StatementArt } from "./brand";
import { ProjectHome } from "./project-home";
import { ProjectBar, MonthMenu } from "./project-bar";
import { Accounts } from "./accounts";
import { Empty, Ledger, type OpenRecord } from "./ledger";
import { Review } from "./review";
import { Notices } from "./notices";
import { useDesk } from "./use-desk";
import "./theme.css";
import "./review.css";
import "./project.css";
import "./register.css";

function Office() {
  const desk = useDesk();
  const { data, busy, error, home, project } = desk;
  const [manage, showAccounts] = useState(false);
  const [selection, select] = useState<{ id: string; append: boolean }>();
  const row = selection && data?.rows.find((r) => r.id === selection.id);
  const open: OpenRecord = (r, append = false) => select({ id: r.id, append });
  return (
    <div className="workspace">
      <header>
        <div className="width split top">
          <div className="brand line">
            <Mark />
            对账单助手 <span>轻量版</span>
          </div>
          {project && (
            <ProjectBar
              key={project.session}
              desk={desk}
              project={project}
              manage={() => showAccounts(true)}
            />
          )}
        </div>
      </header>
      <main className="width">
        {error ? (
          <div role="alert" className="empty">
            <h1>无法载入对账单</h1>
            <p className="break">{error}</p>
            <Button onClick={desk.reload} type="primary" loading={!!busy}>
              重新载入
            </Button>
          </div>
        ) : home && !project ? (
          <ProjectHome home={home} desk={desk} />
        ) : project && !project.last ? (
          <section className="empty">
            <StatementArt />
            <h1>创建第一个月份</h1>
            <p>可先在「账户台账」中添加账户，也可创建月份后直接导入对账单。</p>
            <MonthMenu project={project} desk={desk} />
          </section>
        ) : !data ? (
          <div aria-label="正在载入" aria-busy="true" className="skeleton">
            <Skeleton active paragraph={{ rows: 6 }} />
          </div>
        ) : data.rows.length || data.accounts.length ? (
          <Ledger key={data.month} data={data} desk={desk} open={open} />
        ) : (
          <Empty desk={desk} />
        )}
      </main>
      <footer className="width split">
        <span className="line">
          <ShieldCheck size={15} />
          本机离线
          {project && (
            <span className="work-path truncate" title={project.root}>
              {project.root}
            </span>
          )}
        </span>
        <span role="status">{busy || "v0.3.0"}</span>
      </footer>
      {data && manage && (
        <Accounts
          desk={desk}
          data={data}
          close={() => showAccounts(false)}
          review={async (entry) => {
            if (
              entry.period !== data.month &&
              !(await desk.chooseMonth(entry.period))
            )
              return;
            showAccounts(false);
            open(entry);
          }}
        />
      )}
      {data && selection && row && (
        <Review
          key={row.id}
          desk={desk}
          row={row}
          data={data}
          append={selection.append}
          next={open}
          close={() => select(undefined)}
        />
      )}
      <Notices desk={desk} />
    </div>
  );
}

createRoot(document.getElementById("root")!).render(
  <ConfigProvider
    locale={zhCN}
    theme={{
      token: {
        colorPrimary: "#0E6551",
        colorLink: "#0E6551",
        colorText: "#17332C",
        colorTextSecondary: "#566E65",
        colorTextPlaceholder: "#63796F",
        colorBorder: "#C7D7CE",
        colorBgContainer: "#FFFFFF",
        fontFamily:
          '"Segoe UI","Microsoft YaHei UI","Microsoft YaHei",sans-serif',
        fontSize: 14,
        borderRadius: 7,
        controlHeight: 35,
        controlHeightLG: 43,
        boxShadowSecondary: "0 8px 32px #132D2226",
      },
      components: {
        Button: {
          fontWeight: 500,
          defaultShadow: "none",
          primaryShadow: "none",
        },
      },
    }}
  >
    <App>
      <Office />
    </App>
  </ConfigProvider>,
);

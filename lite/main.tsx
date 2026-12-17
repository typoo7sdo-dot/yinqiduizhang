import { useState } from "react";
import { createRoot } from "react-dom/client";
import { App, Button, ConfigProvider, Skeleton } from "antd";
import zhCN from "antd/locale/zh_CN";
import { BookUser, FolderOpen, RefreshCw, ShieldCheck } from "lucide-react";
import { Mark } from "./brand";
import { Accounts } from "./accounts";
import { Empty, Ledger, type OpenRecord } from "./ledger";
import { Review } from "./review";
import { Notices } from "./notices";
import { useDesk } from "./use-desk";
import "./theme.css";
import "./review.css";

function Office() {
  const desk = useDesk();
  const { data, busy, error } = desk;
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
          <div className="actions">
            <Button
              icon={<BookUser size={17} />}
              disabled={!data || !!busy}
              onClick={() => showAccounts(true)}
            >
              账号管理
            </Button>
            <Button
              type="text"
              icon={<FolderOpen size={17} />}
              disabled={!data || !!busy}
              title={data?.root}
              onClick={() => desk.open("root")}
            >
              工作目录
            </Button>
            <Button
              type="text"
              icon={<RefreshCw size={16} />}
              disabled={!!busy}
              title="刷新记录"
              aria-label="刷新记录"
              onClick={desk.reload}
            />
          </div>
        </div>
      </header>
      <main className="width">
        {!data ? (
          error ? (
            <div role="alert" className="empty">
              <h1>无法载入对账单</h1>
              <p className="break">{error}</p>
              <Button onClick={desk.reload} type="primary" loading={!!busy}>
                重新载入
              </Button>
            </div>
          ) : (
            <div aria-label="正在载入" aria-busy="true" className="skeleton">
              <Skeleton active paragraph={{ rows: 6 }} />
            </div>
          )
        ) : data.rows.length ? (
          <Ledger data={data} desk={desk} open={open} />
        ) : (
          <Empty desk={desk} />
        )}
      </main>
      <footer className="width split">
        <span className="line">
          <ShieldCheck size={15} />
          本机离线
          {data && (
            <span className="work-path truncate" title={data.root}>
              {data.root}
            </span>
          )}
        </span>
        <span role="status">{busy || "v0.1.0"}</span>
      </footer>
      {data && manage && (
        <Accounts desk={desk} data={data} close={() => showAccounts(false)} />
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

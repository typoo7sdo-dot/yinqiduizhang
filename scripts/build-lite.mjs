// Separate artifact directory and app identity keep this build independent
// from the monthly reconciliation desktop application.
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  readFileSync,
  readdirSync,
  mkdirSync,
  copyFileSync,
  existsSync,
} from "node:fs";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
const root = fileURLToPath(new URL("../", import.meta.url));
process.chdir(root);
const configPath = "src-tauri/tauri.lite.conf.json";
const config = JSON.parse(readFileSync(configPath, "utf8"));
// Don't create a partial offline distribution. No downloads at build or runtime.
const modelsDir = resolve("resources/ocr/multilingual");
const models = JSON.parse(readFileSync(join(modelsDir, "models.json"), "utf8"));
for (const name of ["latin", "cyrillic", "arabic", "thai"]) {
  const expected = models.find((item) => item.profile === name)?.sha256;
  const actual = createHash("sha256")
    .update(readFileSync(join(modelsDir, name + ".onnx")))
    .digest("hex");
  if (actual !== expected) throw new Error("离线识别模型缺失或内容不符 " + name);
}
const dest = resolve(".build/lite-target");
const run = (command, args, env = process.env) => {
  const result = spawnSync(command, args, {
    stdio: "inherit",
    env,
    windowsHide: true,
  });
  if (result.error) throw result.error;
  if (result.status !== 0) process.exit(result.status ?? 1);
};
if (process.platform !== "win32") throw new Error("需要 Windows MSVC 编译环境");
const flags = [
  "--remap-path-prefix=" + process.env.USERPROFILE + "=/developer",
  "--remap-path-prefix=" + process.cwd() + "=/bankdesk",
  "-C",
  "link-arg=/PDBALTPATH:%_PDB%",
];
const env = {
  ...process.env,
  TAURI_CONFIG: JSON.stringify(config),
  CARGO_TARGET_DIR: dest,
  CARGO_ENCODED_RUSTFLAGS: flags.join("\x1f"),
};
const npm = (...args) =>
  run(process.execPath, [process.env.npm_execpath, ...args]);
npm("run", "build:lite");
run(
  "cargo",
  [
    "build",
    "--locked",
    "--release",
    "--manifest-path",
    "src-tauri/Cargo.toml",
    "--features",
    "custom-protocol,lite",
  ],
  env,
);
const exe = join(dest, "release/bankdesk.exe");
const bytes = readFileSync(exe);
for (const term of [
  "lite_home",
  "lite_project",
  "lite_month",
  "lite_close",
  "lite_pick",
  "lite_read",
  "lite_skip",
  "lite_reparse",
  "lite_preview",
  "lite_open",
  "lite_backup",
  "lite_snapshot",
  "lite_action",
  "lite_register_preview",
  "lite_register_commit",
  "lite_export",
  ...readdirSync(".build/lite-dist/assets"),
]) {
  if (!bytes.includes(Buffer.from(term)))
    throw new Error("请检查是否嵌入轻量界面和命令 " + term);
}
const out = resolve(".build/lite-portable", "BankDesk-Lite-" + config.version);
mkdirSync(out, { recursive: true });
copyFileSync(exe, join(out, config.productName + ".exe"));
// Copy bundled files without cloning the source directory's ACL on Windows.
function copyResources(from, to) {
  mkdirSync(to, { recursive: true });
  for (const item of readdirSync(from, { withFileTypes: true })) {
    const src = join(from, item.name);
    const dst = join(to, item.name);
    if (item.isDirectory()) copyResources(src, dst);
    else if (item.isFile()) copyFileSync(src, dst);
    else throw new Error("资源目录中有不支持的文件类型 " + src);
  }
}
copyResources("resources", join(out, "resources"));
copyFileSync("LICENSE", join(out, "LICENSE"));
copyFileSync("docs/轻量版使用说明.md", join(out, "使用说明.md"));
console.log("免安装程序已生成", out);
if (process.argv.includes("--installer")) {
  copyFileSync(exe, join(dest, "release", config.mainBinaryName + ".exe"));
  const cli = resolve("node_modules/@tauri-apps/cli/tauri.js");
  if (!existsSync(cli)) throw new Error("请先安装 Tauri CLI");
  run(
    process.execPath,
    [
      cli,
      "bundle",
      "--config",
      configPath,
      "--features",
      "lite",
      "--bundles",
      "nsis",
    ],
    { ...process.env, CARGO_TARGET_DIR: dest },
  );
}

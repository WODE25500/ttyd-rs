# 生产签名与密钥托管

决策日期：2026-12-30

状态：方案已确定；生产私钥尚未生成。

英文权威原文：[signing.md](signing.md)。本文件是完整简体中文译本；若中文与英文原文存在差异，以英文原文为准。

> **安全红线**：生产私钥、加密后的私钥文件及口令只能由仓库所有者在离线环境中生成、使用和保管。绝不得把私钥或口令放入 GitHub、CI、聊天、电子邮件、云存储、仓库、命令行历史、截图或构建日志。签名材料中只有公钥和分离签名可以公开；发布归档包、release manifest 和校验文件可以随正式发布分发，但私钥和口令绝不能公开。

## 决策

ttyd-rs 发布归档包使用 ECDSA P-256（`prime256v1`）和 SHA-256 签名，
并采用 [`scripts/verify-release.ps1`](../scripts/verify-release.ps1) 与
[`scripts/verify-release.sh`](../scripts/verify-release.sh) 已支持的
OpenSSL 兼容分离签名格式。

| 属性 | 决策 |
| --- | --- |
| 签名对象 | 发布归档包的精确字节内容。验签前会先交叉校验 `release.json` 与 `SHA256SUMS.txt`。 |
| 算法 | NIST P-256（`prime256v1`）上的 ECDSA，配合 SHA-256。 |
| 签名编码 | ASN.1 DER，由 `openssl dgst -sha256 -sign` 生成。 |
| 私钥格式 | 使用 AES-256-CBC 加密的 PKCS#8 PEM；口令通过交互方式输入，绝不作为命令行参数。 |
| 公钥格式 | SubjectPublicKeyInfo PEM；离线仪式完成后可以安全提交。 |
| 密钥标识符 | `ttyd-rs-release-p256-2026` |
| 计划公钥路径 | `release/keys/ttyd-rs-release-p256-2026.pem` |
| 签名权限 | 仅仓库所有者 `WODE25500` 可在离线签名工作站执行。 |
| 私钥保管 | 两份分离的离线硬件加密或一次性写入介质；口令保存在所有者密码管理器中，并另存一份密封的离线恢复记录。 |
| 计划有效期 | 至 2028-12-31，或在保管设备更换、泄露或丢失时提前结束。 |
| 轮换/吊销 | 使用带版本号的密钥标识符；密钥状态和吊销列表记录在本文档以及公开安全公告/发布说明中。 |
| 验证器 | OpenSSL 3.0 或更高版本；发布验证在 Windows 上使用 OpenSSL 3.5.7，在 Ubuntu 上使用 OpenSSL 3 软件包。 |
| Windows 分发 | 当前使用 P-256 归档包签名；广泛公开发布前还必须使用受 Microsoft 信任的 Authenticode 和 RFC 3161 时间戳。 |

P-256 在 Windows、Linux 和 macOS 的 OpenSSL 中均受支持，无需引入
自定义签名格式，也无需更改现有的 `dgst -sha256` 验证命令。该密钥紧凑、
符合标准，适合小型项目生成、备份、轮换和验证。ECDSA 签名字节会随机化，
但可复现性针对的是未签名归档包；分离签名本身仍可独立验证。

本项目不选择联网的专用 HSM/KMS。对于没有 CI 签名路径的单所有者项目，
离线加密密钥保管更合适，可让私钥完全远离 GitHub、构建 runner 和网络服务。

签名覆盖精确的归档包字节。release manifest 和校验清单是辅助文件，验证器
会将它们与归档包交叉校验；已签名对象内部用于确认构建身份的权威文件是
`BUILD-INFO.json`。不同的归档包不能满足该签名。

## 公钥分发与信任根

离线仪式完成后，只将公钥提交到
`release/keys/ttyd-rs-release-p256-2026.pem`，并通过经过审阅的变更合入。
同一变更还需在本文档中记录密钥标识符、创建日期、状态以及
SubjectPublicKeyInfo DER 编码的 SHA-256 指纹。

发布说明必须重复给出密钥标识符和完整的公钥指纹。验证者必须从受信任的
仓库检出副本或公开发布/信任页面获取公钥，绝不能从未受信任的发布归档包
或其解压目录中获取公钥。发布归档包不携带自己的信任根。

仓库目前为私有仓库。在任何公开二进制发布之前，公钥和吊销记录必须通过
最终的公开仓库或等效的公开信任页面提供。是否将仓库改为公开，是由所有者
单独决定的事项。

## 离线生成仪式

以下命令供仓库所有者执行。只能在离线工作站运行，并由所有者直接在
OpenSSL 提示符下输入口令。不得把口令粘贴到命令行、shell 历史、CI 变量、
仓库 secret 或日志中。

1. 准备一台断网工作站，安装 OpenSSL 3.0 或更高版本，使用干净的低权限
   操作系统账户，并准备两份彼此分离的离线存储介质。对工作目录设置严格
   权限（Unix 上使用 `umask 077`，Windows 上使用仅所有者可访问的 ACL）。
2. 生成加密的 PKCS#8 私钥。OpenSSL 会提示输入两次口令：

   ```text
   openssl genpkey -algorithm EC \
     -pkeyopt ec_paramgen_curve:P-256 \
     -aes-256-cbc \
     -out ttyd-rs-release-p256-2026.private.pem
   ```

3. 导出并验证公钥：

   ```text
   openssl pkey -in ttyd-rs-release-p256-2026.private.pem \
     -pubout -out ttyd-rs-release-p256-2026.pem
   openssl pkey -in ttyd-rs-release-p256-2026.private.pem -check -noout
   ```

4. 计算公钥指纹，并记录下来，供审阅公钥提交使用：

   ```text
   openssl pkey -pubin -in ttyd-rs-release-p256-2026.pem \
     -outform DER -out ttyd-rs-release-p256-2026.der
   openssl dgst -sha256 ttyd-rs-release-p256-2026.der
   ```

5. 只把加密后的私钥复制到两份离线、硬件加密或一次性写入介质，并分别存放
   在不同安全位置。把口令保存在所有者密码管理器中，并另存一份密封的离线
   恢复记录，且与两份介质分开保管。绝不得保存明文私钥。
6. 回到联网环境时，只携带 `ttyd-rs-release-p256-2026.pem`、公钥指纹和
   保管/日期记录。通过经过审阅的变更提交公钥；绝不得把私钥或口令复制到
   仓库、GitHub Actions、聊天、电子邮件、云存储或构建日志中。

本仓库、CI 和测试都不会生成生产密钥。发布验证测试只在临时目录中生成
临时 P-256 密钥，并在测试结束时删除。

## 离线签名前的发布构建

所有者应在离线签名工作站上，使用固定的 Rust 工具链构建干净的发布提交。
打包脚本会先执行 `cargo build --release --locked [--target <triple>]`，
然后创建归档包、调用签名钩子，最后才写入 release metadata 和
`SHA256SUMS.txt`。脚本默认要求工作树干净；生产发布绝不使用
`-AllowDirty` / `--allow-dirty`。

PowerShell 打包脚本的生产签名钩子示例（逐字取自
[`release.md`](release.md)，其中 `F:\offline` 为示例离线路径）：

```powershell
$output = 'F:\tmp\ttyd-rs-signed'
$archive = Join-Path $output 'ttyd-rs-0.2.0-x86_64-pc-windows-msvc.zip'
.\scripts\package-release.ps1 `
  -OutputDirectory $output `
  -SignCommand 'C:\Program Files\Git\usr\bin\openssl.exe' `
  -SignArgument @(
    'dgst', '-sha256', '-sign',
    'F:\offline\ttyd-rs-release-p256-2026.private.pem',
    '-out', "$archive.sig"
  )
```

Bash 打包脚本通过仓库外的受信任包装脚本使用同一约定：

```bash
./scripts/package-release.sh \
  --output-directory /tmp/ttyd-rs-signed \
  --sign-command /usr/local/bin/openssl-sha256-sign-release
```

`scripts/package-release.ps1` 会把 `-SignArgument` 数组和归档包路径追加到
`-SignCommand` 后面；`scripts/package-release.sh` 调用 `--sign-command`
指向的程序时，只传入归档包路径这一个最终参数。因此 Bash 场景下的
`/usr/local/bin/openssl-sha256-sign-release` 必须是仓库外的受信任包装程序：
它接收归档包路径，调用下面的 OpenSSL 命令，并在签名失败时返回非零退出码。
不要把该包装程序或任何私钥材料提交到仓库。

## 发布签名流程

所有者应在使用固定 Rust 工具链构建干净的发布提交之后，在离线工作站上
执行签名。打包脚本的签名钩子必须在 release metadata 和校验清单最终写入前
运行：

```text
openssl dgst -sha256 \
  -sign <offline-path>/ttyd-rs-release-p256-2026.private.pem \
  -out <release-archive>.sig \
  <release-archive>
```

根据提示交互输入口令。回到联网环境时，只移动归档包、release manifest、
校验清单、分离的 `.sig` 和公钥元数据。上传前先验证传输后的文件：

```powershell
.\scripts\verify-release.ps1 `
  -ReleaseDirectory F:\tmp\ttyd-rs-signed `
  -ArchiveName ttyd-rs-0.2.0-x86_64-pc-windows-msvc.zip `
  -PublicKey .\release\keys\ttyd-rs-release-p256-2026.pem `
  -Verifier 'C:\Program Files\Git\usr\bin\openssl.exe' `
  -Signature F:\tmp\ttyd-rs-signed\ttyd-rs-0.2.0-x86_64-pc-windows-msvc.zip.sig
```

```bash
./scripts/verify-release.sh \
  --release-directory /tmp/ttyd-rs-signed \
  --archive ttyd-rs-0.2.0-x86_64-unknown-linux-gnu.tar.gz \
  --public-key release/keys/ttyd-rs-release-p256-2026.pem \
  --verifier /usr/bin/openssl \
  --signature /tmp/ttyd-rs-signed/ttyd-rs-0.2.0-x86_64-unknown-linux-gnu.tar.gz.sig
```

当验证器程序、公钥或签名缺失，manifest 格式错误，校验和不匹配或签名验证
失败时，验证脚本会失败。CI 永不持有私钥，也不得把未签名产物作为正式发布
版本发布。

**必须通过打包钩子签名**：如果先运行打包脚本，再在事后用裸
`openssl dgst` 命令补签名，release metadata 会记录 `signed: false`，验证器
会拒绝该包。必须让签名在打包脚本写出 metadata 和 `SHA256SUMS.txt` 之前，
通过 `-SignCommand` / `--sign-command` 钩子完成，使 metadata 同时记录
`signed: true` 和 `hook_executed: true`。

## 验证成功与失败场景

成功验证必须同时满足：

- 显式提供 OpenSSL 兼容的验证器程序、位于未受信任发布目录之外的公钥，
  以及分离的 `.sig`；
- release manifest 是精确的 `schema: 1` 结构，工作树为干净状态
  （`dirty: false`），并记录 `signed: true` 与 `hook_executed: true`；
- `SHA256SUMS.txt` 恰好包含归档包和 release manifest 两项，哈希均与实际
  文件一致，manifest 中的 `archive_sha256` 与归档包一致；
- OpenSSL 验证器以零状态退出（直接调用时通常会报告 `Verified OK`）；
  verify-release 脚本依据验证器的退出状态判定签名有效。

成功时，PowerShell 与 Bash 入口会输出：

```text
Verified release manifest and checksums: <archive>
Verified detached SHA-256 signature with: <verifier>
```

以下任一情况都必须失败并阻止上传：

- 缺少验证器程序、公钥、签名、归档包、release manifest 或
  `SHA256SUMS.txt`；
- 验证器程序或公钥位于未受信任的发布目录内部（脚本会主动拒绝）；
- manifest 缺字段、多字段、schema 不等于 1、`dirty: true`、
  `signed` / `hook_executed` 不为 true，或文件名/哈希格式错误；
- 校验清单格式错误、重复、缺少或多余条目，归档包或 manifest 哈希不匹配；
- manifest 的 `archive_sha256` 与归档包不一致；
- 归档包、release manifest、校验清单或分离签名被修改。

自动化测试使用临时 P-256 测试密钥覆盖成功与失败场景，不会生成或读取生产
密钥：

```text
cargo test --locked --test release_verification
```

不要为了手工复现失败场景而修改真实发布文件；失败场景只应在临时测试材料
上进行。

## 职责边界：所有者离线操作与 AC/自动化

仓库所有者 `WODE25500` 是唯一的生产签名者和密钥保管者。以下操作只能在
离线环境由所有者完成：

- 准备断网工作站和离线存储介质；
- 生成加密 PKCS#8 P-256 私钥、设置并输入口令；
- 导出公钥、计算公钥指纹并验证密钥一致性；
- 把加密私钥复制到两份分离的离线介质，单独托管口令和离线恢复记录；
- 使用生产私钥执行发布签名、轮换或吊销响应；
- 获取和使用 Microsoft 信任的 Authenticode 身份及时间戳服务。

AC/自动化（包括 CI、代理和脚本）只能处理公开文件，具体可以：

- 从干净仓库检出并构建未签名候选包、运行测试与安全扫描；
- 使用已提交的公钥、分离签名、release manifest 和校验文件执行
  `verify-release` 验签；
- 从公钥计算并核对 SHA-256 指纹，检查 release metadata 与
  `SHA256SUMS.txt`；
- 公开分发公钥、分离签名、归档包、校验文件和发布说明；
- 准备文档、PR、工单或吊销公告草稿。

AC/自动化绝不得读取、生成、复制、打印、上传或使用生产私钥及其口令，也不得
通过 GitHub Actions、仓库 secret、网络签名服务或 contributor 路径执行
生产签名。仓库只保存公钥和操作流程，不保存生产签名 secret。

## 权限与访问边界

仓库所有者 `WODE25500` 是唯一的生产签名者和密钥保管者。仓库只保存公钥和
本操作流程。GitHub Actions 中没有发布签名 secret，没有 contributor 签名
路径，也没有持有私钥访问权限的自动化发布任务。

## 轮换与泄露/丢失响应

计划中的活动密钥有效期至 2028-12-31，或在所有者更换保管设备时提前结束，
以先发生者为准。

- **例行轮换：** 在离线环境使用新的密钥标识符生成替换密钥（例如
  `ttyd-rs-release-p256-2028`），提交其公钥和指纹，并记录切换日期。保留
  已退役公钥，用于验证旧版本发布包。
- **泄露或丢失：** 立即停止发布，在本文档中把密钥标记为 `revoked`，发布
  GitHub 安全公告或公开吊销通知，并生成替换密钥。使用替换密钥重新签署
  任何仍需分发的产物，并保留吊销记录。
- **信任吊销渠道：** 原始分离 P-256 密钥没有 CRL 或 OCSP 响应器。验证时
  的权威吊销列表是公开仓库中的本文档，加上发布说明和 GitHub 安全公告。

## Windows Authenticode

OpenSSL 归档包签名证明发布来源和完整性，但不能让 Windows PE 可执行文件
获得 SmartScreen 或企业应用控制策略的 Authenticode 认证。在广泛公开
分发 Windows 二进制文件之前，所有者还必须使用受 Microsoft 信任的
Authenticode 证书或云签名身份签署 `ttyd-rs.exe`，添加 RFC 3161 时间戳，
并使用 `signtool verify /pa /all` 验证。

Authenticode 是创建归档包之前、与归档包签名分离的另一个身份和签名步骤，
之后才应用 P-256 归档包签名。受控私有部署不要求 Authenticode，但广泛
公开发布 Windows 二进制文件前必须完成该步骤。

## 仅剩的人工完成发布步骤

当前不存在生产签名密钥。剩余的人工完成签名动作只有：

1. 执行上述离线 P-256 仪式，保护加密私钥和口令，并通过经过审阅的变更只
   提交公钥、密钥标识符和指纹。

在广泛公开发布 Windows 二进制文件前，还必须额外获取并使用受 Microsoft
信任的 Authenticode 身份和时间戳。启用受保护主干规则仍是单独的 GitHub
账户套餐前提，本签名决策不会豁免该要求。

## 英文原文中需要澄清的细节

1. 英文原文把“打包脚本的签名钩子”和单独运行的 `openssl dgst` 命令分开列出，容易
   被误读为可以在打包完成后补签名。中文指南明确：必须通过
   `-SignCommand` / `--sign-command` 在 metadata 和 `SHA256SUMS.txt` 写入前
   完成签名，否则 `signed` / `hook_executed` 不会为 true，验证器会拒绝。
2. `scripts/package-release.sh` 调用 `--sign-command` 指向的程序时，只传入
   归档包路径一个参数，而 `scripts/package-release.ps1` 的 `-SignCommand`
   与 `-SignArgument` 分开传参。因此 Bash 场景需要一个仓库外的受信任包装
   程序，接收归档包路径并调用上述 `openssl dgst` 命令。
3. 英文原文要求在“本文档”记录公钥指纹。所有者完成离线仪式后，应在英文
   权威文档 `docs/signing.md` 中记录公钥标识符、创建日期、状态和完整
   SubjectPublicKeyInfo DER SHA-256 指纹，并同步更新本中文译本和发布说明。

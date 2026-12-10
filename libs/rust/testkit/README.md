# lorebay-testkit

`lorebay-testkit` holds helpers for tests. `database::sqlite` gives a fresh
SQLite file and `database::postgres` a fresh database in a Postgres 18.7
container (Docker required). The test kit starts Postgres on demand and
keeps each process's container running while it has open database handles.
`object_store::object_store` gives a fresh bucket on an
S3-compatible test service, SeaweedFS, which one test run shares in a Docker
container. Crates take it as a dev-dependency only.
`TestObjectStore::locked_bucket` makes a bucket with Object Lock retention.
`conformance_key_provider!`, `conformance_blob_store!`,
`conformance_job_leases!`, `conformance_rate_limiter!` and
`conformance_live_bus!` expand, in a test target, to the scenarios every
adapter of that port passes, given the name of an async function that builds
the adapter; the job leases, rate limiter and live bus sets take two
processes' adapters.

`identity_fixture!()` 在调用处定义公共测试类型 `FakeIssuer`、
`TestSigningKey`、`FakeHostedStore` 与服务器 guard。issuer 通过真实 HTTP
提供 JWKS 和凭据接口。先将 hosted store 绑定到 `AccountInbound`，
场景结束后调用 guard 的 `finish`，等待 HTTP 服务退出。

`conformance_account_store!(factory, Driver)` 选择只读密码账户，追加
`hosted` 选择 inbound 和 setup link 场景。
`conformance_token_verifier!(factory, Driver)` 选择本地令牌，追加
`oidc` 检查 JWKS 轮换、保留边界和获取失败。每个 factory 在全新的数据库
环境中运行借用 driver 的异步回调，并维持数据库与服务器的生命周期。
调用者只需实现环境原语并调用宏；合同断言、请求内容与子场景均由宏定义。

Driver 的接口使用以下公共类型；异步操作返回 `anyhow::Result`：

| 原语 | 返回类型或约定 |
| --- | --- |
| `state()`、`account_store()` | `&AuthState`、`Arc<dyn AccountStore>` |
| 异步 `dispatch(Request<Body>)` | `Result<Response>`；挂载真实 auth 路由 |
| `set_time(SystemTime)` | 设置 `state().clock` 的时间 |
| `take_events()` | `Vec<Event>`；取走本场景观察到的事件 |
| `take_records()`、`snapshot_records()` | `Vec<Vec<OperationWriteRecord>>`；取走或复制提交 |
| 异步 `create_org(Uuid, &str)`、`personal_tenant(&str)` | `Result<Tenant>` |
| 异步 `people_in(&str)` | `Result<Vec<Person>>`；通过 Core 公共接口读取 |
| `sign_local(&Secret<String>, &Value)` | `Result<Secret<String>>`；沿用原令牌的 header |
| `sign_outside(&Value)` | `Result<Secret<String>>`；用初始 issuer key 签名 |
| `issuer()`、`new_signing_key(&str)` | `Result<&FakeIssuer>`、`Result<TestSigningKey>` |
| 异步 `provider_request(&str, Value)` | `Result<Value>`；调用凭据 HTTP 接口 |
| 异步 `issue(&Value)` | `Result<Secret<String>>`；issuer 的真实签发接口 |
| 异步 `credentials(&str)` | `Result<(Secret<String>, Secret<String>)>`；CLI、agent |

本地 profile 不调用 hosted 原语。fixture 与宏在消费 crate 内展开，
因此 testkit 不依赖 auth 或 Core。宏的文档注释也列出这一接口，
调用者无需访问某个 crate 的私有 harness 或重写断言。

## Usage

Run from the repository root:

```bash
moon run libs/rust/testkit:format libs/rust/testkit:lint libs/rust/testkit:build
```

A killed test run leaves its object store container behind. Remove such
containers with:

```bash
docker rm -f $(docker ps -aq --filter label=org.lorebay.testkit=object-store)
```

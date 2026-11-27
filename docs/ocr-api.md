# xiaomi-OCR-0 接口约定

`xPrtSc` 为本地文字识别服务 **xiaomi-OCR-0** 预留了 HTTP 接口，未配置地址时界面显示「OCR 尚未部署」，不会伪造识别结果。

## 端点

配置基址示例：`http://127.0.0.1:18765`（末尾 `/` 会自动去除）。

| 方法 | 路径 | 用途 |
| --- | --- | --- |
| `GET` | `/v1/health` | 探活 |
| `POST` | `/v1/ocr` | 识别 PNG 图像 |

请求头：

```text
Accept: application/json
User-Agent: xPrtSc/0.1.0
Content-Type: application/json
```

## 探活响应

```json
{
  "name": "xiaomi-OCR-0",
  "status": "ok"
}
```

`status` 为 `ok` 或 `healthy`（不区分大小写）时视为可用；HTTP `404`/`501` 显示「OCR 尚未部署」。

## 识别请求与响应

请求体：

```json
{
  "imageBase64": "<PNG Base64，不含 data: 前缀>",
  "language": "zh-CN"
}
```

成功响应：

```json
{
  "ok": true,
  "text": "识别出的全文",
  "lines": [
    {
      "text": "一行",
      "x": 12,
      "y": 40,
      "width": 180,
      "height": 28,
      "confidence": 0.97
    }
  ],
  "error": null
}
```

失败响应（`ok` 为 `false` 时忽略 `text`，仅展示 `error`）：

```json
{
  "ok": false,
  "text": null,
  "lines": [],
  "error": "模型未加载"
}
```

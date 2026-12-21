#Requires -Version 5.1
<#
.SYNOPSIS
    从一个已上传的 release zip 生成 update.json（pinned SHA256）。

.DESCRIPTION
    发布作业在 Create Release 之后调用：先用第二次 download-artifact 的 zip 自算
    摘要，再与 artifact 自带 SHA256SUMS.txt、Create Release 之前记录的已上传摘要
    做两次交叉校验，最后写入 update.json。

    校验顺序与原因：
    1. zip 字节数下限：Get-FileHash 对被截断的 zip 同样给出格式合法的摘要。
    2. SHA256 形状：只防将来换算法/换文件时把畸形值写进 manifest。
    3. SHA256SUMS.txt：同一份 artifact 自带的清单，挡住截断/换包/清单不匹配。
    4. 已上传摘要：第一次 download-artifact 与第二次是不同目录，必须逐字一致，
       否则 pin 描述的不是用户拿到的字节。
    5. changelog：CHANGELOG.md 里该版本至少有一条 `- ` 条目。

.PARAMETER Version
    去掉 v 前缀的版本号，例如 2.0.0。

.PARAMETER ZipPath
    待发布 zip 的路径（第二次 download-artifact 的副本）。

.PARAMETER SumsPath
    artifact 自带的 SHA256SUMS.txt 路径。

.PARAMETER UploadedSha
    Create Release 之前记录的、真正上传的那份 zip 的 SHA256。

.PARAMETER DownloadUrl
    写进 manifest 的下载地址；默认 GitHub Release 的 v<Version> 资产。

.PARAMETER ChangelogPath
    CHANGELOG.md 路径，默认仓库根。

.PARAMETER OutputPath
    输出文件路径，默认仓库根的 update.json。

.PARAMETER Date
    发布日期 yyyy-MM-dd；缺省取中国标准时间的今天。
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Version,
    [Parameter(Mandatory)][string]$ZipPath,
    [Parameter(Mandatory)][string]$SumsPath,
    [Parameter(Mandatory)][string]$UploadedSha,
    [string]$DownloadUrl,
    [string]$ChangelogPath = "CHANGELOG.md",
    [string]$OutputPath = "update.json",
    [string]$Date
)

$ErrorActionPreference = "Stop"

if ([string]::IsNullOrWhiteSpace($Version)) {
    throw "version 不能为空"
}
if (-not $DownloadUrl) {
    $DownloadUrl = "https://github.com/Tydwdh/serial_tool/releases/download/v$Version/hardware-workbench-app.zip"
}
if (-not $Date) {
    $chinaTime = [System.TimeZoneInfo]::ConvertTimeBySystemTimeZoneId((Get-Date), "China Standard Time")
    $Date = $chinaTime.ToString("yyyy-MM-dd")
}

if (-not (Test-Path -LiteralPath $ZipPath -PathType Leaf)) {
    throw "release 产物缺失：$ZipPath"
}
# 下限把关：Get-FileHash 对 0 字节或被截断的产物同样给出格式完全合法的 64 位
# 十六进制摘要。字节数不骗人：被截断的 zip 必须先在这里红，而不是成为所有客户端
# 的 pinned 值。
$minZipBytes = 1048576
$zipBytes = (Get-Item -LiteralPath $ZipPath).Length
if ($zipBytes -lt $minZipBytes) {
    throw "release 产物过小（$zipBytes < $minZipBytes 字节），拒绝用它的摘要作为 pinned 值：$ZipPath"
}
$sha256 = (Get-FileHash -Algorithm SHA256 -LiteralPath $ZipPath).Hash.ToLowerInvariant()
# 形状检查不是防线（同上），留着只防“将来把来源换成别的算法/别的文件时把畸形值
# 静默写进 manifest”。真正兜底的是下面两次比对。
if ($sha256 -notmatch '^[0-9a-f]{64}$') {
    throw "SHA256 形状异常：$sha256"
}

if (-not (Test-Path -LiteralPath $SumsPath -PathType Leaf)) {
    throw "artifact 内缺少 $SumsPath，无法交叉校验 pinned 摘要"
}
$declared = @(Get-Content -LiteralPath $SumsPath | ForEach-Object {
    # 大小写都收：客户端 verify_stream_sha256 用 eq_ignore_ascii_case，清单里的
    # 大写摘要同样合法；比较前统一归一成小写。
    if ($_ -match '^\s*([0-9a-fA-F]{64})\s+hardware-workbench-app\.zip\s*$') {
        $Matches[1].ToLowerInvariant()
    }
})
if ($declared.Count -ne 1) {
    throw "SHA256SUMS.txt 里 hardware-workbench-app.zip 应有且仅有 1 行，实际 $($declared.Count) 行"
}
# `-ne` 默认大小写无关，与客户端 verify_stream_sha256 的 eq_ignore_ascii_case 一致：
# 两侧都只认值、不认写法。
if ($declared[0] -ne $sha256) {
    throw "pinned 摘要与 artifact 自带 SHA256SUMS.txt 不一致：待写 $sha256，声明 $($declared[0])"
}
if ([string]::IsNullOrWhiteSpace($UploadedSha)) {
    throw "未取得已上传产物的摘要（uploaded_zip 步骤的输出为空），拒绝生成 update.json"
}
if ($UploadedSha -ne $sha256) {
    throw "pinned 摘要与已上传到 Release 的 zip 不一致：上传 $UploadedSha，待写 $sha256"
}

$changelog = [System.Collections.Generic.List[string]]::new()
$inVersion = $false
$heading = '^## \[' + [regex]::Escape($Version) + '\](?: - .*)?$'
foreach ($line in Get-Content -LiteralPath $ChangelogPath -Encoding UTF8) {
    if ($line -match $heading) {
        $inVersion = $true
        continue
    }
    if ($inVersion -and $line -match '^## ') {
        break
    }
    if ($inVersion -and $line -match '^- (.+)$') {
        $changelog.Add($Matches[1])
    }
}
if ($changelog.Count -eq 0) {
    throw "No changelog entries found for $Version"
}

$json = @{
    version = $Version
    date = $Date
    tag = "v$Version"
    download_url = $DownloadUrl
    sha256 = $sha256
    changelog = @($changelog)
} | ConvertTo-Json

# 无 BOM 的 UTF-8：serde_json 不应被 BOM 干扰；用 .NET API 而非
# Out-File -Encoding utf8NoBOM，保证 Windows PowerShell 5.1 也能跑。
$utf8NoBom = New-Object System.Text.UTF8Encoding($false)
$fullOutput = [System.IO.Path]::GetFullPath($OutputPath)
$outputDir = [System.IO.Path]::GetDirectoryName($fullOutput)
if (-not (Test-Path -LiteralPath $outputDir -PathType Container)) {
    throw "输出目录不存在：$outputDir"
}
[System.IO.File]::WriteAllText($fullOutput, $json, $utf8NoBom)

Write-Host "update.json pinned sha256: $sha256"
Write-Host "Generated $OutputPath :"
Get-Content -LiteralPath $OutputPath

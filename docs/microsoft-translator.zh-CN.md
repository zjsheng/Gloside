# 申请微软翻译 API 并在 Gloside 中启用

已有翻译器资源？从第 4 步复制密钥。已有密钥和区域代码？直接看第 5 步。只用本地 Q4 的用户可以跳过整篇教程。

## 1　登录 Azure，确认订阅可用

打开 [Azure 门户](https://portal.azure.com/)，用微软账号登录。在顶部搜索「订阅」，确认至少有一个状态为「已启用」的订阅。

第一次使用 Azure？打开 [Azure 账户页面](https://azure.microsoft.com/zh-cn/pricing/purchase-options/azure-account/)，按页面提示完成注册和身份验证。若要求绑卡或升级，请先核对费用。Azure 订阅和下一步的翻译器免费档需要分别确认。

![在顶部搜索框输入「订阅」，点击「服务」下的黄色钥匙图标](translator/sub-zh.png)

如果找不到原来的订阅，先核对账号、右上角的目录和订阅筛选条件。订阅已禁用时，先查看停用原因和恢复选项。

## 2　找到翻译工具，填写基本信息

在同一个搜索框输入「翻译工具」，点击「服务」下的「翻译工具」。也可以[直接打开翻译工具列表](https://portal.azure.com/?l=zh-hans#view/Microsoft_Azure_ProjectOxford/CognitiveServicesHub.MenuView/~/TextTranslation)。

![选择服务下方带蓝色图标的「翻译工具」](translator/search-zh.png)

如果列表里已有可用的翻译器，点击它的名称并跳到第 4 步。需要新建时，点击列表上方的「＋ 创建」。

![在 Microsoft Foundry 的翻译工具页面，点击工具栏最左侧的「＋ 创建」](translator/create-zh.png)

在「基本信息」选择有效订阅。资源组可以复用已有的组，也可以点下方「新建」，输入自己的组名并确定。注意，使用新组进入审阅时，Azure 可能已建立资源组，即使你最终没有创建翻译器。

区域能选「全球」时可以选它。如果出现「创建新资源组时，‘全局’位置不可用」，可以改用已有资源组，或像下图一样选择 East US 等适用区域。名称必须在 Azure 中唯一，请换成自己的英文名称和随机数字。

![实际填写示例。区域为 East US，名称为示例值，定价层选 Free F0](translator/form-zh.png)

想免费使用，请确认「定价层」为 Free F0。如果只看到 S1 等付费档，先停下，检查是否已有 F0 资源。仅用标准文本翻译时，F0 每月最多免费翻译 200 万字符，与自定义翻译训练共用额度。它与 Azure 新用户 12 个月优惠分开，仍需有效订阅。以门户显示和[微软定价页](https://azure.microsoft.com/en-us/pricing/details/translator/)为准。

## 3　审阅并创建

点击页面左下方的「审阅并创建」，等待最终验证完成。

![点击底部蓝色的「审阅并创建」](translator/review-zh.png)

核对订阅、资源组、区域和名称。尤其要看「定价层」这一行，确认是 Free F0。

![审阅页的基本信息。记下区域，下一步配置时要用](translator/summary-zh.png)

确认无误并且确实要部署时，再点击底部的「创建」。如果按钮是灰色，请等待验证完成或根据页面提示修改。

![点击这里的「创建」才会提交翻译器部署](translator/submit-zh.png)

部署成功后点「转到资源」。若页面已关闭，在门户顶部搜索刚填写的资源名称，点开搜索结果即可。

## 4　复制一把密钥，记下区域

在翻译器左侧打开「资源管理 → 密钥和终结点」。点击 KEY 1 或 KEY 2 右边的复制图标，任选一个即可。请勿点击上方的「重新生成密钥」，它会让使用旧密钥的应用失去访问权限。

![微软官方截图。复制红框内的一把密钥，再看下方的 Location/Region](translator/azure-keys.png)

图源为 [Microsoft Learn 翻译器指南](https://learn.microsoft.com/en-us/azure/ai-services/translator/how-to/create-translator-resource)。这张官方截图的区域是 global，在 Gloside 中留空。若跟随第 2 步选择了 East US，请填 eastus。其他地区使用该资源显示的区域代码。下方的终结点网址无需填写。

请勿把密钥发到聊天、截图、问题反馈或公开仓库。

## 5　打开 Gloside 的密钥窗口

点右上角「设置」，在第一行「翻译服务」点击「配置密钥」。首次使用也可以直接点「微软翻译」。

![Gloside 设置页。第一行右侧是「配置密钥」](translator/settings-zh.png)

## 6　测试连接，保存并启用

把密钥粘贴到第一个输入框。第二个输入框按第 4 步填写。下图演示的是区域资源 eastus，Global 用户请保持空白。

![Gloside 测试窗口。先点左下角「测试连接」，成功后点右下角「保存并启用」](translator/key-zh.png)

「测试连接」只向微软发送 Hello，不会保存配置。看到连接成功后，点「保存并启用」。仅测试后点「取消」会放弃本次修改。

回到首页，确认当前服务是微软翻译。选择 English → 简体中文，用「框选翻译」（默认 Ctrl + Alt + F9）框住下一句，检查译文是否表达了火车将在中午到达。

The train arrives at noon.

## 切回离线与删除密钥

微软模式会将截图识别出的文字和请求翻译的 Chrome 网页文字发给微软。截图和文字识别留在本机。处理敏感内容前请切回「本地离线」。

切换引擎会保留当前 Windows 用户凭据管理器里的密钥和区域，下次切回微软可直接使用。「配置密钥 → 删除密钥」只删除本机凭据并切回离线。如密钥泄露，请在 Azure 重新生成受影响的密钥，并更新使用它的应用。

## 连接失败时怎么办？

401 或 403　先核对密钥和区域是否来自同一个资源，再检查订阅状态、访问限制和剩余额度。若刚重新生成密钥，请更新 Gloside。

429　先暂停连续翻译，稍后重试。即使月额度有剩余，也可能触发短时限流。请查看资源用量和[服务限制](https://learn.microsoft.com/azure/ai-services/translator/service-limits)。

连接超时　检查网络、代理和防火墙能否访问 api.cognitive.microsofttranslator.com。暂时无法联网时可手动切回本地离线。

更多帮助　[创建翻译器资源](https://learn.microsoft.com/azure/ai-services/translator/how-to/create-translator-resource) · [错误码说明](https://learn.microsoft.com/azure/ai-services/translator/text-translation/reference/status-response-codes)

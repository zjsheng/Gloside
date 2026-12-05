# Get a Microsoft Translator API key and use it in Gloside

Already have a Translator resource? Start at step 4. If you have a key and region code, skip to step 5. The offline Q4 engine works without Azure.

## 1. Sign in and check your subscription

Sign in to the [Azure portal](https://portal.azure.com/) with your Microsoft account. Search for Subscriptions in the top bar and check that at least one subscription is active.

New to Azure? Open the [Azure account page](https://azure.microsoft.com/en-us/pricing/purchase-options/azure-account/) and follow the registration and identity verification prompts. Review costs before adding payment details or upgrading. You will select the Translator pricing tier separately.

![In the top search box, enter Subscriptions and select the yellow key under Services](translator/sub-en.png)

Missing a subscription? Check your account, directory and subscription filters. For a disabled subscription, review the reason and recovery options.

## 2. Find Translator and fill in the Basics tab

Search for Translator in the same search box. Select Translators under Services. You can also [open the Translator list directly](https://portal.azure.com/?l=en-us#view/Microsoft_Azure_ProjectOxford/CognitiveServicesHub.MenuView/~/TextTranslation).

![Select Translators with the blue icon under Services](translator/search-en.png)

If you already have a working Translator resource, select its name and skip to step 4. Otherwise select + Create above the list.

![Find + Create on the left of the Microsoft Foundry Translator toolbar](translator/create-en.png)

On the Basics tab, select an active subscription. Choose an existing resource group or select Create new, enter a group name and confirm. Azure may create the new group when you proceed to review, even if you never deploy Translator.

![Select a group from the dropdown or use Create new below it](translator/group-en.png)

Choose Global if available and appropriate. If the portal says Global is unavailable when creating a new resource group, use an existing group or choose a supported region such as East US. Pick a globally unique name instead of copying the example.

![The example uses East US. Set Pricing tier to Free F0](translator/form-en.png)

If only paid tiers such as S1 appear, stop and check for an existing F0 resource. F0 includes up to two million characters per month for standard text translation alone. Custom Translation training shares this allowance. This tier is separate from the 12-month Azure introductory offers and requires an active subscription. Check the portal and [current pricing](https://azure.microsoft.com/en-us/pricing/details/translator/).

## 3. Review and create

Select Review + create at the bottom left and wait for final validation.

![Select the blue Review + create button](translator/review-en.png)

Check the subscription, resource group, region and name. For free use, verify that the Pricing tier row says Free F0.

![Check the pricing tier and note your region for Gloside](translator/summary-en.png)

Select Create only when you are ready to deploy. If the button is disabled, wait for validation or resolve the errors shown on the page.

![This Create button submits the Translator deployment](translator/submit-en.png)

After the deployment completes, select Go to resource. If you closed the page, search the portal for the resource name you entered and open the matching result.

## 4. Copy one key and check the region

In the left menu, select Resource Management → Keys and Endpoint. Use the copy icon on the right of either KEY 1 or KEY 2. Avoid Regenerate Key at the top. It invalidates the old key for apps that still use it.

![Microsoft screenshot. Copy either masked key and check Location/Region below it](translator/azure-keys.png)

Source: [Microsoft Learn Translator guide](https://learn.microsoft.com/en-us/azure/ai-services/translator/how-to/create-translator-resource). The screenshot shows global, so leave Region blank in Gloside. If you chose East US in step 2, enter eastus. For other locations, use the region code shown for your resource. You can ignore the endpoint URL.

Keep the key out of chats, screenshots, bug reports and public repositories.

## 5. Open the Gloside key dialog

Select Settings at the top right. In the first row, Translation service, select API key. On first use, selecting Microsoft also opens this dialog.

![Gloside Settings. Find API key on the right of the first row](translator/settings-en.png)

## 6. Test the connection and save

Paste your key into the first field. Fill in the region as described in step 4. The screenshot shows eastus as a regional example. For Global, leave the second field empty.

![Gloside test dialog. Select Test at bottom left, then Save and enable at bottom right](translator/key-en.png)

Test sends only Hello to Microsoft and saves nothing. Once connected, select Save and enable. Cancel discards changes even after a successful test.

Return to the home screen and check that Microsoft is selected. Choose English → Simplified Chinese. Use region translation (default Ctrl + Alt + F9) on the sentence below. Check that the translation says the train will arrive at noon.

The train arrives at noon.

## Switch back or remove a key

Microsoft mode sends recognized text and requested Chrome page text to Microsoft. Screenshots and OCR stay on your PC. Switch to Offline before working with sensitive content.

Windows Credential Manager keeps the key and region for your Windows account when switching engines. Select API key → Delete key to remove the local credential and return to Offline. If a key leaks, regenerate it in Azure and update any apps that use it.

## Troubleshooting

401 or 403　Check that the key and region belong to the same resource. Check subscription status, access restrictions and remaining quota. Update Gloside if you regenerated the key.

429　Pause and retry later. Short-term limits can apply even with monthly allowance left. Check usage and [service limits](https://learn.microsoft.com/azure/ai-services/translator/service-limits).

Timeout　Check network, proxy and firewall access to api.cognitive.microsofttranslator.com. Switch to Offline manually if necessary.

More help　[Create a Translator resource](https://learn.microsoft.com/azure/ai-services/translator/how-to/create-translator-resource) · [Response codes](https://learn.microsoft.com/azure/ai-services/translator/text-translation/reference/status-response-codes)

# BÃ¡o CÃ¡o ThÄƒm DÃ² Khá»Ÿi Äá»™ng & Dá»‹ch Vá»¥ MÃ¡y Tháº­t (S08-T02)

- **Thá»i gian thÄƒm dÃ²:** 2026-11-19T14:31:57.9023016+07:00
- **Há»‡ Ä‘iá»u hÃ nh:** Microsoft Windows NT 10.0.26200.0 (64-bit: True)
- **Sá»‘ má»¥c khá»Ÿi Ä‘á»™ng tÃ¬m tháº¥y:** 12
- **Tá»•ng sá»‘ dá»‹ch vá»¥:** 295 (Äang cháº¡y: 141, Dá»«ng: 154)
- **Tá»•ng sá»‘ tÃ¡c vá»¥ láº­p lá»‹ch:** 402

## Danh sÃ¡ch Má»¥c Khá»Ÿi Äá»™ng PhÃ¡t Hiá»‡n ÄÆ°á»£c

| Pháº¡m vi | TÃªn | Tráº¡ng thÃ¡i (StartupApproved) | Tá»‡p tá»“n táº¡i? | NhÃ  phÃ¡t triá»ƒn (PE) | Lá»‡nh thá»±c thi |
|---|---|---|---|---|---|
| hkcu_run | OneDrive | enabled (0x00000002) | True | Microsoft Corporation | $cmdEscaped |
| hkcu_run | UniKey | enabled (0x00000002) | False | (chÆ°a rÃµ) | $cmdEscaped |
| hkcu_run | Docker Desktop | unknown (0x00000001) | False | (chÆ°a rÃµ) | $cmdEscaped |
| hkcu_run | Zalo | enabled (0x00000002) | True | VNG Corp. | $cmdEscaped |
| hkcu_run | MicrosoftEdgeAutoLaunch_6B770857D9B81538FA9524CBB2D560C5 | enabled (0x00000002) | True | Microsoft Corporation | $cmdEscaped |
| hklm_run | SecurityHealth | enabled (0) | True | Microsoft Corporation | $cmdEscaped |
| hklm_run | WavesSvc | enabled (0) | True | Waves Audio Ltd. | $cmdEscaped |
| hklm_run | RtkAudUService | enabled (0) | True | Realtek Semiconductor | $cmdEscaped |
| hklm_run32 | DocAction_65JU | enabled (0) | True | (chÆ°a rÃµ) | $cmdEscaped |
| hklm_run32 | Dupkey_65JU | enabled (0) | True |   | $cmdEscaped |
| folder_user | 9router.vbs | enabled (0) | True | (chÆ°a rÃµ) | $cmdEscaped |
| folder_user | Send to OneNote.lnk | enabled (0x00000002) | True | (chÆ°a rÃµ) | $cmdEscaped |
## Nháº­n xÃ©t MÃ´i trÆ°á»ng MÃ¡y Tháº­t:
1. CÆ¡ cháº¿ StartupApproved: CÃ¡c khÃ³a registry cÃ³ tá»“n táº¡i vÃ  lÆ°u trá»¯ Ä‘Ãºng cáº¥u trÃºc byte DWORD + FILETIME.
2. Má»¥c khá»Ÿi Ä‘á»™ng HKLM vs HKCU: CÃ¡c má»¥c toÃ n há»‡ thá»‘ng (HKLM) cÃ³ thá»ƒ Ä‘Æ°á»£c kiá»ƒm soÃ¡t tráº¡ng thÃ¡i bá»Ÿi khÃ³a StartupApproved á»Ÿ HKCU cá»§a ngÆ°á»i dÃ¹ng hiá»‡n táº¡i mÃ  khÃ´ng cáº§n quyá»n Admin.
3. Dá»‹ch vá»¥ & TÃ¡c vá»¥: Äá»c hoÃ n toÃ n trÆ¡n tru qua quyá»n ngÆ°á»i dÃ¹ng thÃ´ng thÆ°á»ng (chá»‰-Ä‘á»c), khÃ´ng gáº·p lá»—i phÃ¢n quyá»n (Access Denied).

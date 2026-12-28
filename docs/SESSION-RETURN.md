# Recorded session reference

Generated from one recorded live session. Nothing here is game data:
bodies are decoded against your own schema extraction, and credential or
identifier fields are redacted. Regenerate it with
`python tools/capture/session_report.py <capture>`.

| | |
| --- | --- |
| capture | `mitm-1797929621-1.log` |
| duration | 1642 s |
| application messages | 2178 |
| distinct commands | 292 |

## How to read this session

A fresh account from role creation to the second story quest. The systems that only
appear once you make a new account are marked:

1. **Naming.** `10022`/`10023` check a candidate name before it is committed, then `10020`
   sends gender plus both character names and `10021` answers with `name_code`. The starting
   detective arrives immediately as `10107`.
2. **Login mail and events.** `20612` adds the welcome mail, `20755` pops the sign-in event
   with its per-day reward table.
3. **The prologue**, same shape as the first recording, plus the guide popups
   (`22408`/`22409`, `22402`/`22403`, `21303`/`21304`) and unlock animation
   (`10914`/`10915`).
4. **First quest.** Permanent characters are handed out by `10107` in the middle of it;
   temporary story characters still use `23302`/`23303`.
5. **Free roam.** Disguised monsters (`20008`/`20009`, intel risk `23400` to `23409`),
   world collectibles (`20102` to `20104`), the lock picking minigame (`23960`/`23961`),
   chests and interaction state (`22504` to `22507`).
6. **Meta screens.** Character level up (`10103`/`10104`), player level pushes (`10117`),
   reputation level rewards (`23930` to `23933`), mail claim (`20610`/`20611`), sign-in
   reward (`20753`/`20754`), profile display (`23914`/`23915`), head icon unlock (`23916`).

## Command index

Every application command the client and the server exchanged in this
session, in order of first appearance.

| first | cmd | name | dir | count |
| --- | --- | --- | --- | --- |
| 1.2s | 10001 | `CS_Account_Login` | c2s 1 | 1 |
| 1.2s | 20017 | `CS_IdleState_Report_Req` | c2s 1 | 1 |
| 1.6s | 10002 | `SC_Account_Login` | s2c 1 | 1 |
| 1.7s | 20612 | `SC_Mail_Add_Del_Nft` | s2c 1 | 1 |
| 1.7s | 10031 | `CS_Pak_Key_Query` | c2s 1 | 1 |
| 1.9s | 10032 | `SC_Pak_Key_Ntf` | s2c 5 | 5 |
| 2.2s | 10007 | `CS_Role_Login` | c2s 1 | 1 |
| 2.3s | 10008 | `SC_Role_Login` | s2c 1 | 1 |
| 2.8s | 10035 | `CS_Set_Language_Req` | c2s 2 | 2 |
| 2.8s | 10013 | `CS_Enter_Map` | c2s 4 | 4 |
| 3.1s | 10014 | `SC_Enter_Map` | s2c 4 | 4 |
| 3.1s | 10017 | `SC_Map_Ready_Ntf` | s2c 4 | 4 |
| 3.4s | 10015 | `CS_Fin_Enter_Map` | c2s 4 | 4 |
| 3.5s | 10016 | `SC_Fin_Enter_Map` | s2c 4 | 4 |
| 3.5s | 20309 | `SC_Charge_Debt_State_Ntf` | s2c 1 | 1 |
| 3.5s | 20755 | `SC_SignIn_Activity_Pop` | s2c 2 | 2 |
| 3.5s | 20206 | `SC_Dungeons_Data_Ntf` | s2c 2 | 2 |
| 3.5s | 21156 | `SC_Daily_Mission_Ntf` | s2c 1 | 1 |
| 3.6s | 10744 | `SC_RedPoint_Update_Notify` | s2c 29 | 29 |
| 4.3s | 24520 | `CS_DisableFunctionList` | c2s 4 | 4 |
| 4.3s | 21200 | `CS_Req_Region_Progress` | c2s 4 | 4 |
| 4.3s | 22502 | `CS_InteractState_All_Data_REQ` | c2s 4 | 4 |
| 4.4s | 24521 | `SC_DisableFunctionList` | s2c 4 | 4 |
| 4.5s | 21201 | `SC_Res_Region_Progress` | s2c 4 | 4 |
| 4.5s | 22503 | `SC_InteractState_All_Data_RSP` | s2c 4 | 4 |
| 28.8s | 10022 | `CS_Check_Text` | c2s 1 | 1 |
| 28.9s | 10023 | `SC_Check_Text` | s2c 1 | 1 |
| 36.6s | 10020 | `CS_Init_Role_Gender_And_Name` | c2s 1 | 1 |
| 36.9s | 10107 | `SC_Character_Newcomer_Ntf` | s2c 3 | 3 |
| 36.9s | 23916 | `SC_Profile_Head_Icon_Unlock_Ntf` | s2c 4 | 4 |
| 36.9s | 10217 | `SC_Award_Show_Ntf` | s2c 34 | 34 |
| 36.9s | 10021 | `SC_Init_Role_Gender_And_Name` | s2c 1 | 1 |
| 36.9s | 20802 | `SC_Outside_Attrib_Ntf` | s2c 19 | 19 |
| 36.9s | 10912 | `SC_Unlock_Condition_Update_Ntf` | s2c 21 | 21 |
| 63.9s | 10302 | `SC_Task_ProgressUpdate_Ntf` | s2c 377 | 377 |
| 65.6s | 21800 | `CS_Req_Setting` | c2s 1 | 1 |
| 65.6s | 20014 | `CS_GameTime_Align_Req` | c2s 3 | 3 |
| 65.6s | 10300 | `CS_Task_List` | c2s 3 | 3 |
| 65.6s | 10740 | `CS_RedPoint_List` | c2s 3 | 3 |
| 65.6s | 10320 | `CS_Task_Track_Data_Req` | c2s 3 | 3 |
| 65.6s | 10910 | `CS_Unlock_Data_Get` | c2s 3 | 3 |
| 65.6s | 21400 | `CS_Limit_Group_Req` | c2s 3 | 3 |
| 65.6s | 20800 | `CS_Outside_Attrib_Query` | c2s 3 | 3 |
| 65.6s | 10101 | `CS_Character_List_Req` | c2s 3 | 3 |
| 65.6s | 10210 | `CS_Item_Bag_Get_List` | c2s 3 | 3 |
| 65.6s | 20162 | `CS_Motive_Query` | c2s 3 | 3 |
| 65.6s | 10500 | `CS_Talent_Query` | c2s 3 | 3 |
| 65.6s | 22000 | `CS_Equipment_Data` | c2s 3 | 3 |
| 65.6s | 22800 | `CS_Constellation_Query_Req` | c2s 3 | 3 |
| 65.6s | 23300 | `CS_TmpCharacter_List_Req` | c2s 3 | 3 |
| 65.6s | 10120 | `CS_Character_Teams` | c2s 3 | 3 |
| 65.6s | 10137 | `CS_Character_Guide_Book_Req` | c2s 3 | 3 |
| 65.6s | 10145 | `CS_Character_Override_List_Req` | c2s 3 | 3 |
| 65.7s | 21500 | `CS_Patrol_Monster_Req` | c2s 3 | 3 |
| 65.7s | 21503 | `CS_Patrol_Monster_Pos_Req` | c2s 3 | 3 |
| 65.7s | 10600 | `CS_Buff_Sync` | c2s 6 | 6 |
| 65.7s | 20100 | `CS_Collection_Get_List` | c2s 3 | 3 |
| 65.7s | 21600 | `CS_Req_Horse_Track_Info` | c2s 3 | 3 |
| 65.7s | 22404 | `CS_Rookie_Guide_Infos_Req` | c2s 3 | 3 |
| 65.7s | 21300 | `CS_Req_Guide_Info` | c2s 3 | 3 |
| 65.7s | 10700 | `CS_Case_Data` | c2s 3 | 3 |
| 65.7s | 20350 | `CS_Map_Get_All_Targets` | c2s 3 | 3 |
| 65.7s | 22520 | `CS_Newspaper_All_Req` | c2s 3 | 3 |
| 65.7s | 20310 | `CS_Charge_Debt_State_Req` | c2s 3 | 3 |
| 65.7s | 24161 | `CS_Big_Month_Card_Period_Req` | c2s 3 | 3 |
| 65.7s | 22512 | `CS_Monthly_Card_Reward_Status_REQ` | c2s 3 | 3 |
| 65.7s | 20550 | `CS_Month_Card_Query` | c2s 6 | 6 |
| 65.8s | 21801 | `SC_Res_Setting` | s2c 1 | 1 |
| 65.8s | 20015 | `SC_GameTime_Align_Rsp` | s2c 3 | 3 |
| 65.8s | 10301 | `SC_Task_List` | s2c 3 | 3 |
| 65.8s | 10741 | `SC_RedPoint_List` | s2c 3 | 3 |
| 65.8s | 10321 | `SC_Task_Track_Data_Rsp` | s2c 3 | 3 |
| 65.8s | 10911 | `SC_Unlock_Data_Get` | s2c 3 | 3 |
| 65.8s | 21401 | `SC_Limit_Group_Res` | s2c 3 | 3 |
| 65.8s | 20801 | `SC_Outside_Attrib_Query` | s2c 3 | 3 |
| 65.8s | 10102 | `SC_Character_List_Rsp` | s2c 3 | 3 |
| 65.8s | 10211 | `SC_Item_Bag_Get_List` | s2c 3 | 3 |
| 65.8s | 20163 | `SC_Motive_Query` | s2c 3 | 3 |
| 65.8s | 10501 | `SC_Talent_Query` | s2c 3 | 3 |
| 65.8s | 22001 | `SC_Equipment_Data` | s2c 3 | 3 |
| 65.8s | 22801 | `SC_Constellation_Query_Rsp` | s2c 3 | 3 |
| 65.8s | 23301 | `SC_TmpCharacter_List_Rsp` | s2c 3 | 3 |
| 65.8s | 10121 | `SC_Character_Teams` | s2c 3 | 3 |
| 65.8s | 10138 | `SC_Character_Guide_Book_Rsp` | s2c 3 | 3 |
| 65.8s | 10146 | `SC_Character_Override_List_Rsp` | s2c 3 | 3 |
| 65.8s | 21501 | `SC_Patrol_Monster_Res` | s2c 3 | 3 |
| 65.8s | 21504 | `SC_Patrol_Monster_Pos_Res` | s2c 3 | 3 |
| 65.8s | 10601 | `SC_Buff_Sync` | s2c 6 | 6 |
| 65.8s | 20101 | `SC_Collection_Get_List` | s2c 3 | 3 |
| 65.8s | 21601 | `SC_Res_Horse_Track_Info` | s2c 3 | 3 |
| 65.8s | 22405 | `SC_Rookie_Guide_Infos_Res` | s2c 3 | 3 |
| 65.8s | 21301 | `SC_Res_Guide_Info` | s2c 3 | 3 |
| 65.8s | 10701 | `SC_Case_Data` | s2c 3 | 3 |
| 65.8s | 20351 | `SC_Map_Get_All_Targets` | s2c 3 | 3 |
| 65.8s | 22521 | `SC_Newspaper_All_Rsp` | s2c 3 | 3 |
| 65.8s | 10205 | `SC_PlayerAttr_Update_Ntf` | s2c 4 | 4 |
| 65.9s | 20311 | `SC_Charge_Debt_State_Rsp` | s2c 3 | 3 |
| 65.9s | 24162 | `SC_Big_Month_Card_Period_Rsp` | s2c 3 | 3 |
| 65.9s | 22513 | `SC_Monthly_Card_Reward_Status_RSP` | s2c 3 | 3 |
| 65.9s | 20551 | `SC_Month_Card_Query` | s2c 6 | 6 |
| 66.1s | 21802 | `CS_Req_Set_Setting` | c2s 3 | 3 |
| 66.2s | 21803 | `SC_Res_Set_Setting` | s2c 3 | 3 |
| 66.5s | 20450 | `CS_Achievement_Query` | c2s 6 | 6 |
| 66.5s | 24460 | `CS_Npc_Pos_Req` | c2s 4 | 4 |
| 66.5s | 20019 | `CS_Expose_Get_Line_Data` | c2s 3 | 3 |
| 66.5s | 20023 | `CS_Expose_Get_Region_Count` | c2s 3 | 3 |
| 66.6s | 10810 | `CS_Urban_Memory_Get_Data` | c2s 3 | 3 |
| 66.6s | 10824 | `CS_Urban_Memory_Get_Track_Req` | c2s 3 | 3 |
| 66.6s | 20850 | `CS_Sign_Gift_List_Req` | c2s 3 | 3 |
| 66.6s | 23802 | `CS_Battle_Verify_Switch_Query_Req` | c2s 3 | 3 |
| 66.6s | 20451 | `SC_Achievement_Query` | s2c 6 | 6 |
| 66.7s | 20305 | `CS_Charge_Goods_List` | c2s 3 | 3 |
| 66.8s | 24461 | `SC_Npc_Pos_Res` | s2c 4 | 4 |
| 66.8s | 20020 | `SC_Expose_Get_Line_Data` | s2c 3 | 3 |
| 66.8s | 20024 | `SC_Expose_Get_Region_Count` | s2c 3 | 3 |
| 66.8s | 10811 | `SC_Urban_Memory_Get_Data` | s2c 3 | 3 |
| 66.8s | 10825 | `SC_Urban_Memory_Get_Track_Rsp` | s2c 3 | 3 |
| 66.8s | 20851 | `SC_Sign_Gift_List_Rsp` | s2c 3 | 3 |
| 66.8s | 23803 | `SC_Battle_Verify_Switch_Query_Rsp` | s2c 3 | 3 |
| 66.9s | 20306 | `SC_Charge_Goods_List` | s2c 3 | 3 |
| 67.7s | 10322 | `CS_Task_Track_Req` | c2s 3 | 3 |
| 67.7s | 22518 | `CS_Text_Mask_Query_Req` | c2s 3 | 3 |
| 67.8s | 10323 | `SC_Task_Track_Rsp` | s2c 3 | 3 |
| 67.9s | 22519 | `SC_Text_Mask_Query_Rsp` | s2c 3 | 3 |
| 68.0s | 10742 | `CS_RedPoint_MarkRead` | c2s 16 | 16 |
| 68.1s | 10743 | `SC_RedPoint_MarkRead` | s2c 16 | 16 |
| 68.2s | 20000 | `CS_SavePoint_Unlock` | c2s 21 | 21 |
| 68.2s | 20005 | `CS_SavePoint_Sync` | c2s 24 | 24 |
| 68.4s | 20001 | `SC_SavePoint_Unlock` | s2c 21 | 21 |
| 68.5s | 20006 | `SC_SavePoint_Sync` | s2c 24 | 24 |
| 79.4s | 20027 | `CS_Req_Check_Teleport` | c2s 10 | 10 |
| 79.5s | 20028 | `SC_Res_Check_Teleport` | s2c 10 | 10 |
| 85.2s | 10303 | `CS_Task_ActionUpdate` | c2s 171 | 171 |
| 85.2s | 22408 | `CS_Rookie_Guide_Event_Modify_Req` | c2s 6 | 6 |
| 85.3s | 10304 | `SC_Task_ActionUpdate` | s2c 166 | 166 |
| 85.4s | 22409 | `SC_Rookie_Guide_Event_Modify_Res` | s2c 6 | 6 |
| 86.1s | 22402 | `CS_Rookie_Guide_Step_Complete_Req` | c2s 25 | 25 |
| 86.3s | 22403 | `SC_Rookie_Guide_Step_Complete_Res` | s2c 25 | 25 |
| 170.1s | 22504 | `CS_InteractState_Update_REQ` | c2s 9 | 9 |
| 170.2s | 22505 | `SC_InteractState_Update_RSP` | s2c 9 | 9 |
| 171.7s | 10132 | `CS_Set_Tmp_Team_Req` | c2s 3 | 3 |
| 171.8s | 23302 | `SC_TmpCharacter_Add_Ntf` | s2c 3 | 3 |
| 171.8s | 10133 | `SC_Set_Tmp_Team_Rsp` | s2c 3 | 3 |
| 185.5s | 10913 | `SC_Unlock_Feature_Update_Ntf` | s2c 28 | 28 |
| 187.2s | 10900 | `CS_Progress_Event_Trigger` | c2s 10 | 10 |
| 187.2s | 21303 | `CS_Req_Read_Guide` | c2s 7 | 7 |
| 187.3s | 10901 | `SC_Progress_Event_Trigger` | s2c 10 | 10 |
| 187.5s | 10404 | `SC_Money_Update` | s2c 35 | 35 |
| 187.5s | 21304 | `SC_Res_Read_Guide` | s2c 7 | 7 |
| 187.5s | 24052 | `SC_Store_Goods_List_Ntf` | s2c 4 | 4 |
| 270.1s | 20908 | `CS_Get_Battle_Data_Req` | c2s 36 | 36 |
| 270.4s | 20909 | `SC_Get_Battle_Data_Rsp` | s2c 36 | 36 |
| 282.3s | 22506 | `CS_InteractState_Del_REQ` | c2s 9 | 9 |
| 282.4s | 20900 | `CS_Enter_Battle` | c2s 3 | 3 |
| 282.5s | 22507 | `SC_InteractState_Del_RSP` | s2c 9 | 9 |
| 282.5s | 20901 | `SC_Enter_Battle` | s2c 3 | 3 |
| 282.6s | 20906 | `CS_Start_Battle` | c2s 3 | 3 |
| 282.7s | 20907 | `SC_Start_Battle` | s2c 3 | 3 |
| 283.9s | 23303 | `SC_TmpCharacter_Del_Ntf` | s2c 3 | 3 |
| 342.2s | 23800 | `CS_Battle_Log_Report` | c2s 70 | 70 |
| 342.4s | 23801 | `SC_Battle_Log_Report` | s2c 70 | 70 |
| 372.4s | 24152 | `SC_Big_Month_Card_Data_Ntf` | s2c 2 | 2 |
| 397.4s | 20454 | `SC_Achievement_Complete_Notify` | s2c 5 | 5 |
| 577.1s | 20902 | `CS_Leave_Battle` | c2s 3 | 3 |
| 577.3s | 10115 | `SC_Temporary_Liquid_Pool_Ntf` | s2c 3 | 3 |
| 577.3s | 20903 | `SC_Leave_Battle` | s2c 3 | 3 |
| 584.9s | 20910 | `CS_Clear_Battle_Data_Req` | c2s 27 | 27 |
| 585.0s | 20911 | `SC_Clear_Battle_Data_Rsp` | s2c 26 | 26 |
| 683.9s | 24320 | `CS_Vehicle_Data_Req` | c2s 2 | 2 |
| 683.9s | 24326 | `CS_Vehicle_Horse_Param_Req` | c2s 2 | 2 |
| 683.9s | 23970 | `CS_WorldSkillTree_Data_Req` | c2s 4 | 4 |
| 683.9s | 24500 | `CS_NpcInteractRecord_Get_Data` | c2s 2 | 2 |
| 683.9s | 21900 | `CS_Compose_Get_Recipes` | c2s 2 | 2 |
| 683.9s | 23960 | `CS_LockPicking_Data_Req` | c2s 2 | 2 |
| 683.9s | 20703 | `CS_Dungeons_Full_Data` | c2s 2 | 2 |
| 683.9s | 21150 | `CS_Daily_Mission_Query` | c2s 2 | 2 |
| 683.9s | 24303 | `CS_Furniture_Get_Inventory_Req` | c2s 2 | 2 |
| 683.9s | 24480 | `CS_BlindboxActivity_Data_Req` | c2s 2 | 2 |
| 683.9s | 21206 | `CS_Req_Unlocked_Wind_Roads` | c2s 2 | 2 |
| 683.9s | 21100 | `CS_Battle_Pass_Data` | c2s 2 | 2 |
| 683.9s | 10930 | `CS_Compendium_Get_Data` | c2s 2 | 2 |
| 683.9s | 23000 | `CS_Letter_All_Req` | c2s 2 | 2 |
| 683.9s | 23102 | `CS_Hunt_Book_Query_Req` | c2s 2 | 2 |
| 683.9s | 23400 | `CS_Intel_Risk_Value_Req` | c2s 2 | 2 |
| 683.9s | 23403 | `CS_Favorite_Gameplay_Full_Req` | c2s 2 | 2 |
| 683.9s | 23407 | `CS_Intel_Center_Info_Req` | c2s 2 | 2 |
| 683.9s | 10313 | `CS_Task_Accept_Info_Req` | c2s 2 | 2 |
| 683.9s | 23900 | `CS_Profile_Full_Data_Req` | c2s 2 | 2 |
| 683.9s | 23980 | `CS_Chat_Get_Conv_List` | c2s 2 | 2 |
| 684.0s | 24321 | `SC_Vehicle_Data_Rsp` | s2c 2 | 2 |
| 684.0s | 24327 | `SC_Vehicle_Horse_Param_Rsp` | s2c 2 | 2 |
| 684.0s | 23971 | `SC_WorldSkillTree_Data_Rsp` | s2c 4 | 4 |
| 684.0s | 24501 | `SC_NpcInteractRecord_Get_Data` | s2c 2 | 2 |
| 684.0s | 21901 | `SC_Compose_Get_Recipes` | s2c 2 | 2 |
| 684.0s | 23961 | `SC_LockPicking_Data_Rsp` | s2c 2 | 2 |
| 684.1s | 20704 | `SC_Dungeons_Full_Data` | s2c 2 | 2 |
| 684.1s | 21151 | `SC_Daily_Mission_Query` | s2c 2 | 2 |
| 684.1s | 24304 | `SC_Furniture_Get_Inventory_Rsp` | s2c 2 | 2 |
| 684.1s | 24481 | `SC_BlindboxActivity_Data_Rsp` | s2c 2 | 2 |
| 684.1s | 21207 | `SC_Res_Unlocked_Wind_Roads` | s2c 2 | 2 |
| 684.1s | 21101 | `SC_Battle_Pass_Data` | s2c 2 | 2 |
| 684.1s | 10931 | `SC_Compendium_Get_Data` | s2c 2 | 2 |
| 684.1s | 23001 | `SC_Letter_All_Rsp` | s2c 2 | 2 |
| 684.1s | 23103 | `SC_Hunt_Book_Query_Rsp` | s2c 2 | 2 |
| 684.1s | 23401 | `SC_Intel_Risk_Value_Rsp` | s2c 2 | 2 |
| 684.1s | 23404 | `SC_Favorite_Gameplay_Full_Rsp` | s2c 2 | 2 |
| 684.1s | 23408 | `SC_Intel_Center_Info_Rsp` | s2c 2 | 2 |
| 684.1s | 10314 | `SC_Task_Accept_Info_Rsp` | s2c 2 | 2 |
| 684.1s | 23981 | `SC_Chat_Get_Conv_List` | s2c 2 | 2 |
| 684.1s | 23901 | `SC_Profile_Full_Data_Rsp` | s2c 2 | 2 |
| 684.8s | 20500 | `CS_House_Info_Req` | c2s 2 | 2 |
| 684.8s | 22700 | `CS_Wanted_Talent_Req` | c2s 2 | 2 |
| 684.8s | 21700 | `CS_Activity_List_Req` | c2s 4 | 4 |
| 684.8s | 22300 | `CS_Req_Affinity_Info` | c2s 4 | 4 |
| 684.8s | 10400 | `CS_Shop_Goods` | c2s 2 | 2 |
| 684.8s | 22913 | `CS_Wanted_Gem_Chain_Req` | c2s 2 | 2 |
| 685.0s | 20501 | `SC_House_Info_Rsp` | s2c 2 | 2 |
| 685.0s | 22701 | `SC_Wanted_Talent_Rsp` | s2c 2 | 2 |
| 685.0s | 21701 | `SC_Activity_List_Res` | s2c 4 | 4 |
| 685.0s | 22301 | `SC_Res_Affinity_Info` | s2c 4 | 4 |
| 685.0s | 10401 | `SC_Shop_Goods` | s2c 2 | 2 |
| 685.0s | 22914 | `SC_Wanted_Gem_Chain_Rsp` | s2c 2 | 2 |
| 685.7s | 20008 | `CS_Expose_Get_Monster_List` | c2s 17 | 17 |
| 685.8s | 24032 | `CS_Friend_Setting_List_Req` | c2s 2 | 2 |
| 685.8s | 24034 | `CS_Friend_Update_Setting_Req` | c2s 2 | 2 |
| 685.8s | 22525 | `CS_Follow_Reward_Req` | c2s 2 | 2 |
| 685.8s | 20009 | `SC_Expose_Get_Monster_List` | s2c 17 | 17 |
| 685.9s | 22526 | `SC_Follow_Reward_Rsp` | s2c 2 | 2 |
| 685.9s | 24033 | `SC_Friend_Setting_List_Rsp` | s2c 2 | 2 |
| 685.9s | 24035 | `SC_Friend_Update_Setting_Rsp` | s2c 2 | 2 |
| 686.2s | 10036 | `SC_Set_Language_Rsp` | s2c 1 | 1 |
| 687.6s | 20600 | `CS_Mail_Get_List` | c2s 3 | 3 |
| 687.8s | 20601 | `SC_Mail_Get_List` | s2c 3 | 3 |
| 707.9s | 23002 | `SC_Letter_Recv_Ntf` | s2c 1 | 1 |
| 719.8s | 23930 | `CS_Player_Level_Reward_Data_Req` | c2s 2 | 2 |
| 719.9s | 23931 | `SC_Player_Level_Reward_Data_Rsp` | s2c 2 | 2 |
| 722.7s | 23932 | `CS_Player_Level_Reward_Claim_Req` | c2s 2 | 2 |
| 722.8s | 10212 | `SC_Item_Bag_Change_Ntf` | s2c 12 | 12 |
| 722.8s | 23933 | `SC_Player_Level_Reward_Claim_Rsp` | s2c 2 | 2 |
| 730.4s | 23009 | `CS_Letter_Mark_Page_Opened_Req` | c2s 1 | 1 |
| 730.4s | 23003 | `CS_Letter_Read_Req` | c2s 1 | 1 |
| 730.5s | 23010 | `SC_Letter_Mark_Page_Opened_Rsp` | s2c 1 | 1 |
| 730.7s | 23004 | `SC_Letter_Read_Rsp` | s2c 1 | 1 |
| 737.5s | 20452 | `CS_Achievement_Claim_Reward` | c2s 7 | 7 |
| 737.7s | 20453 | `SC_Achievement_Claim_Reward` | s2c 7 | 7 |
| 759.7s | 10914 | `CS_Unlock_Feature_Play_Animation_Req` | c2s 2 | 2 |
| 759.9s | 10915 | `SC_Unlock_Feature_Play_Animation_Rsp` | s2c 2 | 2 |
| 832.8s | 10206 | `SC_Precious_Award_Show_Ntf` | s2c 2 | 2 |
| 832.8s | 22330 | `SC_Affinity_Memoir_Event_Add_Ntf` | s2c 2 | 2 |
| 833.0s | 22328 | `CS_Req_Affinity_Memoir_Event_List` | c2s 2 | 2 |
| 833.2s | 22329 | `SC_Res_Affinity_Memoir_Event_List` | s2c 2 | 2 |
| 853.3s | 10108 | `CS_Character_Update_Team` | c2s 1 | 1 |
| 853.4s | 10109 | `SC_Character_Update_Team` | s2c 1 | 1 |
| 917.3s | 21402 | `SC_Limit_Group_Ntf` | s2c 12 | 12 |
| 917.4s | 20007 | `SC_GameTime_Slip_Ntf` | s2c 1 | 1 |
| 934.5s | 10318 | `CS_Task_Get_Req` | c2s 1 | 1 |
| 934.6s | 10319 | `SC_Task_Get_Rsp` | s2c 1 | 1 |
| 936.4s | 20012 | `CS_GameTime_Setup_Req` | c2s 1 | 1 |
| 936.6s | 20013 | `SC_GameTime_Setup_Res` | s2c 1 | 1 |
| 936.7s | 21204 | `SC_Unlock_Sub_Region_Ntf` | s2c 2 | 2 |
| 936.7s | 21205 | `SC_Sub_Region_Update_Ntf` | s2c 9 | 9 |
| 951.5s | 10103 | `CS_Character_Level_Up` | c2s 1 | 1 |
| 951.6s | 10104 | `SC_Character_Level_Up` | s2c 1 | 1 |
| 957.9s | 22100 | `CS_Req_Abyss_Info` | c2s 1 | 1 |
| 958.1s | 20751 | `CS_SignIn_Activity_Data` | c2s 3 | 3 |
| 958.2s | 22101 | `SC_Res_Abyss_Info` | s2c 1 | 1 |
| 958.3s | 20752 | `SC_SignIn_Activity_Data` | s2c 3 | 3 |
| 961.9s | 20753 | `CS_SignIn_Activity_Reward` | c2s 2 | 2 |
| 962.0s | 20754 | `SC_SignIn_Activity_Reward` | s2c 2 | 2 |
| 967.4s | 23200 | `CS_Task_Activity_Data_Req` | c2s 8 | 8 |
| 967.5s | 23201 | `SC_Task_Activity_Data_Rsp` | s2c 8 | 8 |
| 1025.6s | 20602 | `CS_Mail_Read` | c2s 1 | 1 |
| 1025.8s | 20603 | `SC_Mail_Read` | s2c 1 | 1 |
| 1029.4s | 20610 | `CS_Mail_Recv_All_Attachments` | c2s 1 | 1 |
| 1029.6s | 20611 | `SC_Mail_Recv_All_Attachments` | s2c 1 | 1 |
| 1229.3s | 23902 | `CS_Profile_Query_Req` | c2s 2 | 2 |
| 1229.5s | 23903 | `SC_Profile_Query_Rsp` | s2c 2 | 2 |
| 1234.4s | 23914 | `CS_Profile_Change_Display_Characters_Req` | c2s 1 | 1 |
| 1234.5s | 23915 | `SC_Profile_Change_Display_Characters_Rsp` | s2c 1 | 1 |
| 1302.1s | 20102 | `CS_Collection_Operate` | c2s 19 | 19 |
| 1302.2s | 20103 | `SC_Collection_Operate` | s2c 19 | 19 |
| 1345.2s | 20104 | `SC_Collection_Data_Ntf` | s2c 9 | 9 |
| 1347.1s | 10117 | `SC_Player_Level_Data_Ntf` | s2c 3 | 3 |
| 1425.4s | 20025 | `SC_Expose_Region_Count_Change` | s2c 1 | 1 |
| 1433.2s | 23402 | `SC_Intel_Risk_Value_Ntf` | s2c 1 | 1 |
| 1433.2s | 23409 | `SC_Intel_Coin_Earned_Ntf` | s2c 1 | 1 |
| 1549.7s | 10821 | `SC_Urban_Memory_Obtain_Item_Ntf` | s2c 2 | 2 |
| 1549.7s | 10932 | `SC_Compendium_Data_Update_Notify` | s2c 2 | 2 |
| 1593.1s | 10316 | `CS_Task_Accept_Cond_Update_Req` | c2s 1 | 1 |
| 1593.2s | 10315 | `SC_Task_Accept_Info_Ntf` | s2c 2 | 2 |
| 1593.2s | 10317 | `SC_Task_Accept_Cond_Update_Rsp` | s2c 1 | 1 |
| 1613.7s | 10852 | `SC_Newbie_Progress_Update_Ntf` | s2c 1 | 1 |

## State spine

Only the commands that move state, in order, one line each:

```
     1.2s c2s   10001 CS_Account_Login                       {"appid#6": "<redacted>", "auth_ver#13": "5633", "channel_name#7": "<redacted>", "channel_token#8": "<redacted>", "channel_uid#10": "<redacted>", "dcsession_id#21": "<redacted>", "device_info#24": "<r…
     1.6s s2c   10002 SC_Account_Login                       {"brief_role#6": {"role_id#1": "<redacted>"}, "connect_identify_id#2": "<redacted>", "env#12": "50642d52656c656173652d41534941", "notify_id#11": "70726f645f6f6666696369616c5f61736961", "userid#8": "<r…
     2.2s c2s   10007 CS_Role_Login                          {"role_id#1": "<redacted>"}
     2.3s s2c   10008 SC_Role_Login                          {"login_id#11": "<redacted>", "map_id#5": 900001001001, "time_zone_offset_seconds#10": 28800, "today_first_login#6": true}
     2.8s c2s   10013 CS_Enter_Map                           {"map_id#2": 900001001001, "map_type#3": 2, "next_return_pos#6": 0, "role_id#1": "<redacted>"}
     3.1s s2c   10014 SC_Enter_Map                           {"map_id#3": 900001001001, "map_info#5": {"current_gametime#1": 1020, "current_weather#2": 3}, "role_id#2": "<redacted>"}
     3.1s s2c   10017 SC_Map_Ready_Ntf                       {"last_logout_location#3": {}, "map_id#1": 900001001001}
     3.4s c2s   10015 CS_Fin_Enter_Map                       {"map_id#2": 900001001001, "map_type#3": 2, "role_id#1": "<redacted>"}
     3.5s s2c   10016 SC_Fin_Enter_Map                       {"last_logout_location#6": {}, "map_id#3": 900001001001, "role_id#2": "<redacted>", "role_info#4": {"base_info#1": {"level_data#10": {"team_level#3": 1, "world_level_cur#2": 1, "world_level_max#1": 1}…
     3.6s s2c   10744 SC_RedPoint_Update_Notify              {"notify_type#1": 1, "updated_dynamic_red_point_list#3": [{"bussiness_ids#2": ["e907fb07"], "red_point_id#1": 19001}, {"bussiness_ids#2": ["b254b154cd53"], "red_point_id#1": 19101}, {"bussiness_ids#2"…
     4.3s c2s   24520 CS_DisableFunctionList                 
     4.3s c2s   21200 CS_Req_Region_Progress                 
     4.3s c2s   22502 CS_InteractState_All_Data_REQ          
     4.4s s2c   24521 SC_DisableFunctionList                 {"system_id_list#2": ["9e03"]}
     4.5s s2c   21201 SC_Res_Region_Progress                 
     4.5s s2c   22503 SC_InteractState_All_Data_RSP          
    36.9s s2c   10217 SC_Award_Show_Ntf                      {"items#1": [{"is_new#3": true, "item_count#2": 1, "item_id#1": 22210001}, {"is_new#3": true, "item_count#2": 1, "item_id#1": 22210012}], "source#3": 119, "type#2": 1}
    36.9s s2c   20802 SC_Outside_Attrib_Ntf                  {"data#1": {"attrib_data#2": [{"attrib_type#1": 101, "total_base#2": 7056000}, {"attrib_type#1": 102, "total_base#2": 428000}, {"attrib_type#1": 103, "total_base#2": 347000}, {"attrib_type#1": 104, "t…
    36.9s s2c   10912 SC_Unlock_Condition_Update_Ntf         {"unlock_condition_list#1": ["8dfcf6349d91e0bf01d9d79430addfe0bf01a5b8e0bf018db4e4bf01eda6debf01f5cddebf01f1d08f13fdf4debf01e5f0e2bf01a5a9e5bf019d82e5bf01ed97e3bf018d91ec5fc9e42a859cdfbf0195dbe4bf0185…
    37.0s s2c   10744 SC_RedPoint_Update_Notify              {"notify_type#1": 1, "updated_dynamic_red_point_list#3": [{"bussiness_ids#2": ["c9af12"], "red_point_id#1": 6005}, {"bussiness_ids#2": ["b1ea01"], "red_point_id#1": 6004}, {"bussiness_ids#2": ["dccbcb…
    62.6s c2s   10013 CS_Enter_Map                           {"map_id#2": 205001001001, "map_type#3": 0, "next_return_pos#6": 0, "role_id#1": "<redacted>"}
    62.7s s2c   10014 SC_Enter_Map                           {"map_id#3": 205001001001, "map_info#5": {"current_gametime#1": 1020, "current_weather#2": 3}, "role_id#2": "<redacted>"}
    62.7s s2c   10017 SC_Map_Ready_Ntf                       {"born_pos_type#5": 1, "last_logout_location#3": {}, "map_id#1": 205001001001}
    63.8s c2s   10015 CS_Fin_Enter_Map                       {"map_id#2": 205001001001, "map_type#3": 0, "role_id#1": "<redacted>"}
    63.9s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100010700, "progress#2": 1}], "step_id#1": 1000107}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
    63.9s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100011000}], "step_id#1": 1000110}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
    63.9s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 3, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100010700, "progress#2": 1}], "step_id#1": 1000107}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": …
    63.9s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100011000}], "step_id#1": 1000110}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
    63.9s s2c   10016 SC_Fin_Enter_Map                       {"born_pos_type#8": 1, "last_logout_location#6": {}, "map_id#3": 205001001001, "role_id#2": "<redacted>", "role_info#4": {"base_info#1": {"gender#4": 2, "level_data#10": {"team_level#3": 1, "world_lev…
    65.6s c2s   10300 CS_Task_List                           
    65.6s c2s   10320 CS_Task_Track_Data_Req                 
    65.6s c2s   20800 CS_Outside_Attrib_Query                
    65.6s c2s   10210 CS_Item_Bag_Get_List                   
    65.6s c2s   23300 CS_TmpCharacter_List_Req               
    65.6s c2s   10120 CS_Character_Teams                     
    65.7s c2s   21500 CS_Patrol_Monster_Req                  
    65.7s c2s   10600 CS_Buff_Sync                           
    65.7s c2s   24520 CS_DisableFunctionList                 
    65.7s c2s   21200 CS_Req_Region_Progress                 
    65.7s c2s   22502 CS_InteractState_All_Data_REQ          
    65.8s s2c   10301 SC_Task_List                           {"task_data#4": {"processing_tasks#2": [{"current_step#3": {"actions#2": [{"action_id#1": 100011000}], "step_id#1": 1000110}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}, {"current_s…
    65.8s s2c   10741 SC_RedPoint_List                       {"dynamic_red_point_list#3": [{"bussiness_ids#2": ["e199cc0a"], "red_point_id#1": 29105}, {"bussiness_ids#2": ["81b6cd0a"], "red_point_id#1": 29109}, {"bussiness_ids#2": ["914e8c8d06"], "red_point_id#…
    65.8s s2c   10321 SC_Task_Track_Data_Rsp                 
    65.8s s2c   10911 SC_Unlock_Data_Get                     {"unlock_condition_list#2": ["8dfcf6349d91e0bf01d9d79430addfe0bf01a5b8e0bf018db4e4bf01eda6debf01f5cddebf01f1d08f13fdf4debf01e5f0e2bf01a5a9e5bf019d82e5bf01ed97e3bf018d91ec5fc9e42a859cdfbf0195dbe4bf0185…
    65.8s s2c   20801 SC_Outside_Attrib_Query                {"data#2": [{"attrib_data#2": [{"attrib_type#1": 101, "total_base#2": 7056000}, {"attrib_type#1": 102, "total_base#2": 428000}, {"attrib_type#1": 103, "total_base#2": 347000}, {"attrib_type#1": 104, "…
    65.8s s2c   10102 SC_Character_List_Rsp                  {"list#2": [{"character_id#2": 1001, "inst_id#1": 73624064726741249, "level#3": 1}]}
    65.8s s2c   10211 SC_Item_Bag_Get_List                   
    65.8s s2c   10501 SC_Talent_Query                        {"infos#2": [{"inst_id#1": 73624064726741249}]}
    65.8s s2c   23301 SC_TmpCharacter_List_Rsp               
    65.8s s2c   10121 SC_Character_Teams                     {"cur_team#3": {"attrib_data#6": [{"attrib_data#2": [{"attrib_type#1": 101, "total_base#2": 7056000}, {"attrib_type#1": 102, "total_base#2": 428000}, {"attrib_type#1": 103, "total_base#2": 347000}, {"…
    65.8s s2c   21501 SC_Patrol_Monster_Res                  
    65.8s s2c   10601 SC_Buff_Sync                           
    65.8s s2c   24521 SC_DisableFunctionList                 {"system_id_list#2": ["9e03"]}
    65.8s s2c   10701 SC_Case_Data                           
    65.8s s2c   21201 SC_Res_Region_Progress                 
    65.8s s2c   22503 SC_InteractState_All_Data_RSP          
    65.8s s2c   10205 SC_PlayerAttr_Update_Ntf               {"update_attrs#1": [{"attr_type#1": 2, "value_uint32#3": 29}]}
    66.5s c2s   20450 CS_Achievement_Query                   
    66.5s c2s   24460 CS_Npc_Pos_Req                         {"map_ids#1": ["a9908cd8fb05"]}
    66.6s c2s   23802 CS_Battle_Verify_Switch_Query_Req      
    66.6s s2c   20451 SC_Achievement_Query                   {"data#2": {"achievement_group_list#2": [{"achievement_group_id#1": 503}, {"achievement_group_id#1": 502}, {"achievement_group_id#1": 501}, {"achievement_group_id#1": 403}, {"achievement_group_id#1": …
    66.8s s2c   24461 SC_Npc_Pos_Res                         {"npcs#2": [{"id#1": 20500004, "pos#2": {"x#1": -2012, "y#2": -1647, "z#3": 4276}, "rot#3": {}}, {"id#1": 20500001, "pos#2": {"x#1": -591000, "y#2": 1000, "z#3": -6000}, "rot#3": {}}, {"id#1": 2050000…
    66.8s s2c   23803 SC_Battle_Verify_Switch_Query_Rsp      {"report_enabled#1": true}
    67.0s s2c   10744 SC_RedPoint_Update_Notify              {"notify_type#1": 1, "updated_dynamic_red_point_list#3": [{"bussiness_ids#2": ["03"], "red_point_id#1": 60002}, {"bussiness_ids#2": ["fe55fd55fa55f955ff55"], "red_point_id#1": 60000}]}
    67.7s c2s   10322 CS_Task_Track_Req                      {"task#1": {"task_id#1": 10001, "task_type#2": 1}, "world_map_id#2": 205}
    67.7s c2s   10600 CS_Buff_Sync                           
    67.8s s2c   10323 SC_Task_Track_Rsp                      {"task#2": {"task_id#1": 10001, "task_type#2": 1}, "world_map_id#3": 205}
    67.9s s2c   10601 SC_Buff_Sync                           
    68.2s c2s   20000 CS_SavePoint_Unlock                    {"savepoint_id#1": 20500004}
    68.2s c2s   20005 CS_SavePoint_Sync                      {"savepoint_id#1": 20500004}
    68.4s s2c   20001 SC_SavePoint_Unlock                    {"savepoint_id#2": 20500004}
    68.5s s2c   20006 SC_SavePoint_Sync                      {"savepoint_id#2": 20500004}
    85.2s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100011000, "progress#3": 1, "task_type#2": 1}
    85.2s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100011300, "progress#3": 1, "task_type#2": 1}
    85.3s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100011000, "progress#4": 1, "task_type#3": 1}
    85.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100011300}], "step_id#1": 1000113}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
    85.3s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100011500, "progress#3": 1, "task_type#2": 1}
    85.3s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100011501, "progress#3": 1, "task_type#2": 1}
    85.3s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100011502, "progress#3": 1, "task_type#2": 1}
    85.4s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100011300, "progress#4": 1, "task_type#3": 1}
    85.4s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100011500}, {"action_id#1": 100011501}, {"action_id#1": 100011502}], "step_id#1": 1000115}, "is_activated#4": true, "task_id#1": 10…
    85.5s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100011500, "progress#4": 1, "task_type#3": 1}
    85.5s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100011501, "progress#4": 1, "task_type#3": 1}
    85.5s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100011502, "progress#4": 1, "task_type#3": 1}
    85.5s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100011600}, {"action_id#1": 100011601}], "step_id#1": 1000116}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
    93.0s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100011601, "progress#3": 1, "task_type#2": 1}
    93.0s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100011701, "progress#3": 1, "task_type#2": 1}
    93.1s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100011601, "progress#4": 1, "task_type#3": 1}
    93.1s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100011700}, {"action_id#1": 100011701}], "step_id#1": 1000117}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
    93.2s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100011701, "progress#4": 1, "task_type#3": 1}
   139.3s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100011700, "progress#3": 1, "task_type#2": 1}
   139.4s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100011800, "progress#3": 1, "task_type#2": 1}
   139.5s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100012000, "progress#3": 1, "task_type#2": 1}
   139.5s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100011700, "progress#4": 1, "task_type#3": 1}
   139.5s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100011800}], "step_id#1": 1000118}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   139.5s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100012100, "progress#3": 1, "task_type#2": 1}
   139.6s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100011800, "progress#4": 1, "task_type#3": 1}
   139.6s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100012000}], "step_id#1": 1000120}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   139.6s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100012000, "progress#4": 1, "task_type#3": 1}
   139.6s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100012100}], "step_id#1": 1000121}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   139.6s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100012200, "progress#3": 1, "task_type#2": 1}
   139.7s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100012300, "progress#3": 1, "task_type#2": 1}
   139.7s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100012100, "progress#4": 1, "task_type#3": 1}
   139.7s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100012200}], "step_id#1": 1000122}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   139.7s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100012400, "progress#3": 1, "task_type#2": 1}
   139.9s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100012200, "progress#4": 1, "task_type#3": 1}
   139.9s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100012300}], "step_id#1": 1000123}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   139.9s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100012300, "progress#4": 1, "task_type#3": 1}
   139.9s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100012400}], "step_id#1": 1000124}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   140.0s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100012400, "progress#4": 1, "task_type#3": 1}
   140.0s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100012500}], "step_id#1": 1000125}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   143.9s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100012500, "progress#3": 1, "task_type#2": 1}
   144.0s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100012701, "progress#3": 1, "task_type#2": 1}
   144.1s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100012500, "progress#4": 1, "task_type#3": 1}
   144.1s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100012700}, {"action_id#1": 100012701}], "step_id#1": 1000127}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   144.2s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100012701, "progress#4": 1, "task_type#3": 1}
   149.1s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100012700, "progress#3": 1, "task_type#2": 1}
   149.2s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100012700, "progress#4": 1, "task_type#3": 1}
   149.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100013000}], "step_id#1": 1000130}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   156.4s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100013000, "progress#3": 1, "task_type#2": 1}
   156.5s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100013301, "progress#3": 1, "task_type#2": 1}
   156.6s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100013000, "progress#4": 1, "task_type#3": 1}
   156.6s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100013300}, {"action_id#1": 100013301}], "step_id#1": 1000133}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   156.7s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100013301, "progress#4": 1, "task_type#3": 1}
   163.5s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100013300, "progress#3": 1, "task_type#2": 1}
   163.6s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100013300, "progress#4": 1, "task_type#3": 1}
   163.6s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100013500}], "step_id#1": 1000135}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   165.7s c2s   20000 CS_SavePoint_Unlock                    {"savepoint_id#1": 20500001}
   165.7s c2s   20005 CS_SavePoint_Sync                      {"savepoint_id#1": 20500001}
   165.8s s2c   20001 SC_SavePoint_Unlock                    {"savepoint_id#2": 20500001}
   165.9s s2c   20006 SC_SavePoint_Sync                      {"savepoint_id#2": 20500001}
   170.1s c2s   22504 CS_InteractState_Update_REQ            {"interact_state#1": {"inst_id#2": 205001001001, "state#3": 20501, "type#1": 1}}
   170.2s s2c   22505 SC_InteractState_Update_RSP            {"interact_state#2": {"inst_id#2": 205001001001, "state#3": 20501, "type#1": 1}}
   171.2s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100013500, "progress#3": 1, "task_type#2": 1}
   171.3s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100013700, "progress#3": 1, "task_type#2": 1}
   171.3s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100013800, "progress#3": 1, "task_type#2": 1}
   171.3s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100013500, "progress#4": 1, "task_type#3": 1}
   171.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100013700}], "step_id#1": 1000137}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   171.4s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1000139000, "progress#3": 1, "task_type#2": 1}
   171.4s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100013901, "progress#3": 1, "task_type#2": 1}
   171.5s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100013700, "progress#4": 1, "task_type#3": 1}
   171.5s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100013800}], "step_id#1": 1000138}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   171.5s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100013800, "progress#4": 1, "task_type#3": 1}
   171.5s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1000139000}], "step_id#1": 10001390}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   171.6s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1000139000, "progress#4": 1, "task_type#3": 1}
   171.6s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100013900}, {"action_id#1": 100013901}], "step_id#1": 1000139}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   171.6s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100013901, "progress#4": 1, "task_type#3": 1}
   171.7s c2s   10132 CS_Set_Tmp_Team_Req                    {"team_src#2": {"src#1": 100010146, "src_ext#2": 1}, "team_type#1": 6}
   171.8s s2c   23302 SC_TmpCharacter_Add_Ntf                {"list#1": [{"attrib_data#4": [{"attrib_type#1": 101, "total_add#4": 3528000, "total_base#2": 19568976}, {"attrib_type#1": 102, "total_add#4": 805500, "total_base#2": 2324405, "total_multi#3": 3230}, …
   171.8s s2c   10133 SC_Set_Tmp_Team_Rsp                    {"cur_team#4": {"attrib_data#6": [{"attrib_data#2": [{"attrib_type#1": 101, "total_add#4": 3528000, "total_base#2": 19568976}, {"attrib_type#1": 102, "total_add#4": 805500, "total_base#2": 2324405, "t…
   171.8s s2c   20802 SC_Outside_Attrib_Ntf                  {"data#1": {"attrib_data#2": [{"attrib_type#1": 101, "total_base#2": 7056000}, {"attrib_type#1": 102, "total_base#2": 428000}, {"attrib_type#1": 103, "total_base#2": 347000}, {"attrib_type#1": 104, "t…
   171.8s s2c   20802 SC_Outside_Attrib_Ntf                  {"data#1": {"attrib_data#2": [{"attrib_type#1": 101, "total_add#4": 3528000, "total_base#2": 19568976}, {"attrib_type#1": 102, "total_add#4": 805500, "total_base#2": 2324405, "total_multi#3": 3230}, {…
   178.1s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100013900, "progress#3": 1, "task_type#2": 1}
   178.2s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100014000, "progress#3": 1, "task_type#2": 1}
   178.3s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100013900, "progress#4": 1, "task_type#3": 1}
   178.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100014000}], "step_id#1": 1000140}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   178.4s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100014000, "progress#4": 1, "task_type#3": 1}
   178.4s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100014300}], "step_id#1": 1000143}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   183.3s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100014300, "progress#3": 1, "task_type#2": 1}
   183.5s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100014300, "progress#4": 1, "task_type#3": 1}
   183.5s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100014500}], "step_id#1": 1000145}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   185.4s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100014500, "progress#3": 1, "task_type#2": 1}
   185.5s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100014500, "progress#4": 1, "task_type#3": 1}
   185.5s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1000145000}], "step_id#1": 10001450}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   185.5s s2c   10913 SC_Unlock_Feature_Update_Ntf           {"unlock_feature_list#1": [{"feature_id#1": 43}, {"feature_id#1": 36}, {"feature_id#1": 33}, {"feature_id#1": 31}, {"feature_id#1": 19}, {"feature_id#1": 18}, {"feature_id#1": 56}, {"feature_id#1": 10…
   185.5s s2c   10913 SC_Unlock_Feature_Update_Ntf           {"unlock_feature_list#1": [{"feature_id#1": 43}, {"feature_id#1": 36}, {"feature_id#1": 33}, {"feature_id#1": 31}, {"feature_id#1": 19}, {"feature_id#1": 18}, {"feature_id#1": 1003}, {"feature_id#1": …
   185.7s s2c   10912 SC_Unlock_Condition_Update_Ntf         {"unlock_condition_list#1": ["b1beb90e8dfcf6349d91e0bf01d9d79430addfe0bf01a5b8e0bf018db4e4bf01eda6debf01f5cddebf01f1d08f13fdf4debf01e5f0e2bf01a5a9e5bf019d82e5bf01ed97e3bf018d91ec5fc9e42a859cdfbf0195db…
   187.2s c2s   10900 CS_Progress_Event_Trigger              {"args#2": ["31313031323031"], "event#1": 15}
   187.2s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1000145000, "progress#3": 1, "task_type#2": 1}
   187.3s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1000102500, "progress#3": 1, "task_type#2": 1}
   187.3s s2c   10913 SC_Unlock_Feature_Update_Ntf           {"unlock_feature_list#1": [{"feature_id#1": 43}, {"feature_id#1": 36}, {"feature_id#1": 33}, {"feature_id#1": 31}, {"feature_id#1": 19}, {"feature_id#1": 18}, {"feature_id#1": 1003}, {"feature_id#1": …
   187.3s s2c   10901 SC_Progress_Event_Trigger              {"args#3": ["31313031323031"]}
   187.5s s2c   10404 SC_Money_Update                        {"amount#3": 1, "type#2": 3}
   187.5s s2c   10217 SC_Award_Show_Ntf                      {"items#1": [{"is_new#3": true, "item_count#2": 1, "item_id#1": 770002}], "source#3": 34, "type#2": 1}
   187.5s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1000145000, "progress#4": 1, "task_type#3": 1}
   187.5s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1000102500}], "step_id#1": 10001025}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   187.5s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1000102500, "progress#4": 1, "task_type#3": 1}
   187.5s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100014600}], "step_id#1": 1000146}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   187.5s s2c   10913 SC_Unlock_Feature_Update_Ntf           {"unlock_feature_list#1": [{"feature_id#1": 43}, {"feature_id#1": 36}, {"feature_id#1": 33}, {"feature_id#1": 31}, {"feature_id#1": 19}, {"feature_id#1": 18}, {"feature_id#1": 1003}, {"feature_id#1": …
   187.5s s2c   10913 SC_Unlock_Feature_Update_Ntf           {"unlock_feature_list#1": [{"feature_id#1": 43}, {"feature_id#1": 36}, {"feature_id#1": 33}, {"feature_id#1": 31}, {"feature_id#1": 19}, {"feature_id#1": 18}, {"feature_id#1": 1003}, {"feature_id#1": …
   187.5s s2c   10913 SC_Unlock_Feature_Update_Ntf           {"unlock_feature_list#1": [{"feature_id#1": 43}, {"feature_id#1": 36}, {"feature_id#1": 33}, {"feature_id#1": 31}, {"feature_id#1": 19}, {"feature_id#1": 18}, {"feature_id#1": 1003}, {"feature_id#1": …
   189.0s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100014600, "progress#3": 1, "task_type#2": 1}
   189.2s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100014600, "progress#4": 1, "task_type#3": 1}
   189.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1000100100}], "step_id#1": 10001001}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   189.7s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1000100100, "progress#3": 1, "task_type#2": 1}
   189.9s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1000100100, "progress#4": 1, "task_type#3": 1}
   189.9s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1000100200}], "step_id#1": 10001002}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   191.8s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1000100200, "progress#3": 1, "task_type#2": 1}
   191.9s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1000100200, "progress#4": 1, "task_type#3": 1}
   191.9s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1000100300}], "step_id#1": 10001003}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   193.4s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1000100300, "progress#3": 1, "task_type#2": 1}
   193.4s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1000100400, "progress#3": 1, "task_type#2": 1}
   193.5s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1000100300, "progress#4": 1, "task_type#3": 1}
   193.5s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1000100400}], "step_id#1": 10001004}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   193.7s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1000100400, "progress#4": 1, "task_type#3": 1}
   193.7s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1000100500}], "step_id#1": 10001005}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   196.0s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1000100500, "progress#3": 1, "task_type#2": 1}
   196.1s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1000100500, "progress#4": 1, "task_type#3": 1}
   196.1s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1000100600}], "step_id#1": 10001006}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   197.3s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1000100600, "progress#3": 1, "task_type#2": 1}
   197.4s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1000100600, "progress#4": 1, "task_type#3": 1}
   197.4s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1000100700}], "step_id#1": 10001007}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   197.7s s2c   10912 SC_Unlock_Condition_Update_Ntf         {"unlock_condition_list#1": ["b1beb90e8dfcf6349d91e0bf01d9d79430addfe0bf01a5b8e0bf018db4e4bf01eda6debf01f5cddebf01f1d08f13fdf4debf01e5f0e2bf01a5a9e5bf018dddebc6019d82e5bf01ed97e3bf018d91ec5fc9e42a859c…
   202.5s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1000100700, "progress#3": 1, "task_type#2": 1}
   202.6s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1000100700, "progress#4": 1, "task_type#3": 1}
   202.6s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1000100800}, {"action_id#1": 1000100801}], "step_id#1": 10001008}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   206.0s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1000100801, "progress#3": 1, "task_type#2": 1}
   206.0s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1000100800, "progress#3": 1, "task_type#2": 1}
   206.0s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 10001008000, "progress#3": 1, "task_type#2": 1}
   206.1s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1000100801, "progress#4": 1, "task_type#3": 1}
   206.1s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 10001008000}], "step_id#1": 100010080}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   206.3s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1000100800, "progress#4": 1, "task_type#3": 1}
   206.3s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 10001008000, "progress#4": 1, "task_type#3": 1}
   206.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1000100900}], "step_id#1": 10001009}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   216.5s s2c   10912 SC_Unlock_Condition_Update_Ntf         {"unlock_condition_list#1": ["bd85ba0eb1beb90e8dfcf6349d91e0bf01d9d79430addfe0bf01a5b8e0bf018db4e4bf01eda6debf01f5cddebf01f1d08f13fdf4debf01e5f0e2bf01a5a9e5bf018dddebc6019d82e5bf01ed97e3bf018d91ec5fc9…
   218.4s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1000100900, "progress#3": 1, "task_type#2": 1}
   218.5s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1000102600, "progress#3": 1, "task_type#2": 1}
   218.5s s2c   10404 SC_Money_Update                        {"amount#3": 2, "type#2": 3}
   218.5s s2c   10217 SC_Award_Show_Ntf                      {"items#1": [{"item_count#2": 1, "item_id#1": 770002}], "source#3": 34, "type#2": 1}
   218.6s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1000100900, "progress#4": 1, "task_type#3": 1}
   218.6s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1000102600}], "step_id#1": 10001026}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   218.6s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1000102600, "progress#4": 1, "task_type#3": 1}
   218.6s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1000101000}], "step_id#1": 10001010}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   218.6s s2c   10913 SC_Unlock_Feature_Update_Ntf           {"unlock_feature_list#1": [{"feature_id#1": 43}, {"feature_id#1": 36}, {"feature_id#1": 33}, {"feature_id#1": 31}, {"feature_id#1": 19}, {"feature_id#1": 18}, {"feature_id#1": 1003}, {"feature_id#1": …
   218.6s s2c   10913 SC_Unlock_Feature_Update_Ntf           {"unlock_feature_list#1": [{"feature_id#1": 43}, {"feature_id#1": 36}, {"feature_id#1": 33}, {"feature_id#1": 31}, {"feature_id#1": 19}, {"feature_id#1": 18}, {"feature_id#1": 1003}, {"feature_id#1": …
   219.2s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1000101000, "progress#3": 1, "task_type#2": 1}
   219.2s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1000101100, "progress#3": 1, "task_type#2": 1}
   219.2s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1000101200, "progress#3": 1, "task_type#2": 1}
   219.3s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1000101000, "progress#4": 1, "task_type#3": 1}
   219.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1000101100}], "step_id#1": 10001011}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   219.4s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1000101100, "progress#4": 1, "task_type#3": 1}
   219.4s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1000101200}], "step_id#1": 10001012}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   219.4s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1000101200, "progress#4": 1, "task_type#3": 1}
   219.4s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1000101300}], "step_id#1": 10001013}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   222.1s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1000101300, "progress#3": 1, "task_type#2": 1}
   222.2s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1000101400, "progress#3": 1, "task_type#2": 1}
   222.2s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1000101500, "progress#3": 1, "task_type#2": 1}
   222.3s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1000101300, "progress#4": 1, "task_type#3": 1}
   222.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1000101400}], "step_id#1": 10001014}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   222.4s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1000101400, "progress#4": 1, "task_type#3": 1}
   222.4s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1000101500}], "step_id#1": 10001015}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   222.4s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1000101500, "progress#4": 1, "task_type#3": 1}
   222.4s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1000101600}], "step_id#1": 10001016}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   235.5s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1000101600, "progress#3": 1, "task_type#2": 1}
   235.6s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1000101600, "progress#4": 1, "task_type#3": 1}
   235.6s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1000101700}], "step_id#1": 10001017}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   247.1s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1000101700, "progress#3": 1, "task_type#2": 1}
   247.1s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1000101800, "progress#3": 1, "task_type#2": 1}
   247.2s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1000101900, "progress#3": 1, "task_type#2": 1}
   247.2s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1000101700, "progress#4": 1, "task_type#3": 1}
   247.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1000101800}], "step_id#1": 10001018}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   247.3s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1000101800, "progress#4": 1, "task_type#3": 1}
   247.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1000101900}], "step_id#1": 10001019}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   247.3s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1000101900, "progress#4": 1, "task_type#3": 1}
   247.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1000102000}], "step_id#1": 10001020}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   249.3s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1000102000, "progress#3": 1, "task_type#2": 1}
   249.4s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1000102000, "progress#4": 1, "task_type#3": 1}
   249.4s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1000102100}], "step_id#1": 10001021}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   252.4s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1000102100, "progress#3": 1, "task_type#2": 1}
   252.6s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1000102100, "progress#4": 1, "task_type#3": 1}
   252.6s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1000102200}], "step_id#1": 10001022}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   256.7s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1000102200, "progress#3": 1, "task_type#2": 1}
   256.8s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1000102200, "progress#4": 1, "task_type#3": 1}
   256.8s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1000102300}], "step_id#1": 10001023}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   260.8s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1000102300, "progress#3": 1, "task_type#2": 1}
   260.8s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1000102400, "progress#3": 1, "task_type#2": 1}
   260.8s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100015700, "progress#3": 1, "task_type#2": 1}
   261.0s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1000102300, "progress#4": 1, "task_type#3": 1}
   261.0s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1000102400}], "step_id#1": 10001024}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   261.0s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1000102400, "progress#4": 1, "task_type#3": 1}
   261.0s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100015700}], "step_id#1": 1000157}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   261.1s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100015700, "progress#4": 1, "task_type#3": 1}
   261.1s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100015900}], "step_id#1": 1000159}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   261.1s s2c   10913 SC_Unlock_Feature_Update_Ntf           {"unlock_feature_list#1": [{"feature_id#1": 43}, {"feature_id#1": 36}, {"feature_id#1": 33}, {"feature_id#1": 31}, {"feature_id#1": 19}, {"feature_id#1": 18}, {"feature_id#1": 1003}, {"feature_id#1": …
   261.1s s2c   10913 SC_Unlock_Feature_Update_Ntf           {"unlock_feature_list#1": [{"feature_id#1": 43}, {"feature_id#1": 36}, {"feature_id#1": 33}, {"feature_id#1": 31}, {"feature_id#1": 19}, {"feature_id#1": 18}, {"feature_id#1": 1003}, {"feature_id#1": …
   261.9s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100015900, "progress#3": 1, "task_type#2": 1}
   262.1s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100015900, "progress#4": 1, "task_type#3": 1}
   262.1s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100016000}], "step_id#1": 1000160}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   262.5s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100016000, "progress#3": 1, "task_type#2": 1}
   262.6s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100016000, "progress#4": 1, "task_type#3": 1}
   262.6s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100016200}], "step_id#1": 1000162}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   269.0s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100016200, "progress#3": 1, "task_type#2": 1}
   269.1s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100016200, "progress#4": 1, "task_type#3": 1}
   269.1s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100016300}], "step_id#1": 1000163}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   270.1s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100016300, "progress#3": 1, "task_type#2": 1}
   270.2s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100016300, "progress#4": 1, "task_type#3": 1}
   270.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100016500}], "step_id#1": 1000165}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   275.2s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100016500, "progress#3": 1, "task_type#2": 1}
   275.3s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100016500, "progress#4": 1, "task_type#3": 1}
   275.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100016700}], "step_id#1": 1000167}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   278.7s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100016700, "progress#3": 1, "task_type#2": 1}
   278.8s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100016700, "progress#4": 1, "task_type#3": 1}
   278.8s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100016800}], "step_id#1": 1000168}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   279.8s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100016800, "progress#3": 1, "task_type#2": 1}
   279.9s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100016800, "progress#4": 1, "task_type#3": 1}
   279.9s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100017000}], "step_id#1": 1000170}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   282.3s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100017000, "progress#3": 1, "task_type#2": 1}
   282.3s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100017700, "progress#3": 1, "task_type#2": 1}
   282.3s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100017701, "progress#3": 1, "task_type#2": 1}
   282.3s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100017702, "progress#3": 1, "task_type#2": 1}
   282.3s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100017703, "progress#3": 1, "task_type#2": 1}
   282.3s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100017704, "progress#3": 1, "task_type#2": 1}
   282.3s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100017705, "progress#3": 1, "task_type#2": 1}
   282.4s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100017601, "progress#3": 1, "task_type#2": 1}
   282.4s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100017602, "progress#3": 1, "task_type#2": 1}
   282.4s c2s   20900 CS_Enter_Battle                        {"battle_field_id#2": 1000001, "battle_play_id#6": 100017601, "battle_type#1": 4}
   282.4s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100017000, "progress#4": 1, "task_type#3": 1}
   282.4s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100017700}, {"action_id#1": 100017701}, {"action_id#1": 100017702}, {"action_id#1": 100017703}, {"action_id#1": 100017704}, {"actio…
   282.5s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100017700, "progress#4": 1, "task_type#3": 1}
   282.5s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100017701, "progress#4": 1, "task_type#3": 1}
   282.5s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100017702, "progress#4": 1, "task_type#3": 1}
   282.5s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100017703, "progress#4": 1, "task_type#3": 1}
   282.5s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100017704, "progress#4": 1, "task_type#3": 1}
   282.5s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100017705, "progress#4": 1, "task_type#3": 1}
   282.5s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100017600}, {"action_id#1": 100017601}, {"action_id#1": 100017602}], "step_id#1": 1000176}, "is_activated#4": true, "task_id#1": 10…
   282.5s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100017601, "progress#4": 1, "task_type#3": 1}
   282.5s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100017602, "progress#4": 1, "task_type#3": 1}
   282.5s s2c   20901 SC_Enter_Battle                        {"battle_field_id#4": 1000001, "battle_type#3": 4, "battle_uid#2": 73624064726286297, "random_seed#5": 1642835819}
   282.6s c2s   20906 CS_Start_Battle                        {"battle_field_id#3": 1000001, "battle_type#2": 4, "battle_uid#1": 73624064726286297}
   282.7s s2c   20907 SC_Start_Battle                        {"battle_field_id#4": 1000001, "battle_type#3": 4, "battle_uid#2": 73624064726286297}
   283.8s c2s   10132 CS_Set_Tmp_Team_Req                    {"team_src#2": {"src#1": 100010135, "src_ext#2": 1}, "team_type#1": 6}
   283.9s s2c   23303 SC_TmpCharacter_Del_Ntf                {"list#1": ["a4e4d487a696e48201"]}
   283.9s s2c   23302 SC_TmpCharacter_Add_Ntf                {"list#1": [{"attrib_data#4": [{"attrib_type#1": 101, "total_add#4": 10584000, "total_base#2": 43524744}, {"attrib_type#1": 102, "total_add#4": 2334500, "total_base#2": 5082323, "total_multi#3": 4500}…
   283.9s s2c   23302 SC_TmpCharacter_Add_Ntf                {"list#1": [{"attrib_data#4": [{"attrib_type#1": 101, "total_add#4": 10584000, "total_base#2": 43524744}, {"attrib_type#1": 102, "total_add#4": 2334500, "total_base#2": 5082323, "total_multi#3": 4500}…
   283.9s s2c   10133 SC_Set_Tmp_Team_Rsp                    {"cur_team#4": {"attrib_data#6": [{"attrib_data#2": [{"attrib_type#1": 101, "total_add#4": 10584000, "total_base#2": 43524744}, {"attrib_type#1": 102, "total_add#4": 2334500, "total_base#2": 5082323, …
   283.9s s2c   20802 SC_Outside_Attrib_Ntf                  {"data#1": {"attrib_data#2": [{"attrib_type#1": 101, "total_base#2": 7056000}, {"attrib_type#1": 102, "total_base#2": 428000}, {"attrib_type#1": 103, "total_base#2": 347000}, {"attrib_type#1": 104, "t…
   283.9s s2c   20802 SC_Outside_Attrib_Ntf                  {"data#1": {"attrib_data#2": [{"attrib_type#1": 101, "total_add#4": 10584000, "total_base#2": 43524744}, {"attrib_type#1": 102, "total_add#4": 2334500, "total_base#2": 5082323, "total_multi#3": 4500},…
   283.9s s2c   20802 SC_Outside_Attrib_Ntf                  {"data#1": {"attrib_data#2": [{"attrib_type#1": 101, "total_add#4": 10584000, "total_base#2": 43524744}, {"attrib_type#1": 102, "total_add#4": 2334500, "total_base#2": 5082323, "total_multi#3": 4500},…
   342.1s c2s   22504 CS_InteractState_Update_REQ            {"interact_state#1": {"inst_id#2": 205001001001, "state#3": 20501, "type#1": 1}}
   342.2s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 51159, "segment_id#2": 1, "start_frame#3": 51158, "state#6": {"characters#4": [{"attrib_data#2": [{"attrib_type#1": 1, "value#2": 54108744}, {"attrib…
   342.4s s2c   22505 SC_InteractState_Update_RSP            {"interact_state#2": {"inst_id#2": 205001001001, "state#3": 20501, "type#1": 1}}
   342.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 1}
   347.2s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 51667, "events#5": [{"add_affix#12": {"affix_atom_ids#3": ["a9902baa902b"], "affix_id#2": 7066, "character_id#4": 1001, "inst_id#1": 7362406472674176…
   347.3s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 2}
   348.0s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100017600, "progress#3": 1, "task_type#2": 1}
   348.1s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100018000, "progress#3": 1, "task_type#2": 1}
   348.2s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100018300, "progress#3": 1, "task_type#2": 1}
   348.2s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100017600, "progress#4": 1, "task_type#3": 1}
   348.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100018000}], "step_id#1": 1000180}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   348.3s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100018000, "progress#4": 1, "task_type#3": 1}
   348.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100018300}], "step_id#1": 1000183}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   348.3s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100018300, "progress#4": 1, "task_type#3": 1}
   348.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100018600}], "step_id#1": 1000186}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   352.2s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 52236, "events#5": [{"frame_id#1": 51759, "seq_in_frame#3": 1, "skill_cast#10": {"character_id#4": 70101, "inst_id#1": 7010101, "skill_id#2": 7010101…
   352.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 3}
   357.2s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 52793, "events#5": [{"attack_hit#15": {"attack_info_id#3": 3392, "attack_source_id#8": 70101017, "attack_source_type#7": 1, "attack_uid#2": 2, "chara…
   357.3s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 4}
   362.2s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 53338, "events#5": [{"frame_id#1": 53168, "seq_in_frame#3": 1, "skill_cast#10": {"character_id#4": 1001, "inst_id#1": 73624064726741760, "skill_id#2"…
   362.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 5}
   367.2s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 53896, "events#5": [{"attack_hit#15": {"attack_info_id#3": 1573, "attack_source_id#8": 10011031, "attack_source_type#7": 1, "attack_uid#2": 6, "chara…
   367.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 6}
   372.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 54442, "events#5": [{"attack_hit#15": {"attack_info_id#3": 1573, "attack_source_id#8": 10011031, "attack_source_type#7": 1, "attack_uid#2": 14, "char…
   372.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 7}
   377.2s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 55007, "events#5": [{"frame_id#1": 54831, "seq_in_frame#3": 1, "skill_cast#10": {"character_id#4": 1001, "inst_id#1": 73624064726741760, "skill_id#2"…
   377.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 8}
   382.2s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 55548, "events#5": [{"frame_id#1": 55011, "seq_in_frame#3": 2, "skill_cast#10": {"character_id#4": 1001, "inst_id#1": 73624064726741760, "skill_id#2"…
   382.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 9}
   387.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 56114, "events#5": [{"deactive_affix#23": {"affix_atom_id#3": 42040, "affix_id#2": 4204, "character_id#4": 1001, "inst_id#1": 73624064726741760}, "fr…
   387.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 10}
   392.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 56646, "events#5": [{"frame_id#1": 56200, "seq_in_frame#3": 1, "summon_spawn#17": {"character_id#2": 1001, "inst_id#1": 73624064726741760, "skill_id#…
   392.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 11}
   397.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 57219, "events#5": [{"frame_id#1": 56750, "seq_in_frame#3": 1, "skill_cast#10": {"character_id#4": 1001, "inst_id#1": 73624064726741760, "skill_id#2"…
   397.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 12}
   397.4s s2c   20454 SC_Achievement_Complete_Notify         {"achievement_id#1": 40109, "finish_time#3": 1797930018840, "progress#2": 10000}
   397.5s s2c   10744 SC_RedPoint_Update_Notify              {"notify_type#1": 1, "updated_static_red_point_list#2": ["d40f"]}
   402.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 57775, "events#5": [{"frame_id#1": 57242, "seq_in_frame#3": 2, "skill_cast#10": {"character_id#4": 1001, "inst_id#1": 73624064726741760, "skill_id#2"…
   402.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 13}
   407.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 58340, "events#5": [{"attribute_mutations#5": [{"accepted#8": true, "attribute_type#1": 102, "config_index#10": 1, "operation#2": 6, "source_id#5": 1…
   407.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 14}
   412.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 58899, "events#5": [{"attack_hit#15": {"attack_info_id#3": 1307, "attack_source_id#8": 10022015, "attack_source_type#7": 1, "attack_uid#2": 62, "char…
   412.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 15}
   414.0s c2s   10900 CS_Progress_Event_Trigger              {"args#2": ["3230303034"], "event#1": 161}
   414.2s s2c   10912 SC_Unlock_Condition_Update_Ntf         {"unlock_condition_list#1": ["bd85ba0eb1beb90e8dfcf6349d91e0bf01d9d79430addfe0bf01a5b8e0bf018db4e4bf01a9e2b90eeda6debf01f5cddebf01f1d08f13fdf4debf01e5f0e2bf01a5a9e5bf018dddebc6019d82e5bf01ed97e3bf018d…
   414.2s s2c   10901 SC_Progress_Event_Trigger              {"args#3": ["3230303034"]}
   417.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 59531, "events#5": [{"attack_hit#15": {"attack_info_id#3": 1312, "attack_source_id#8": 10021021, "attack_source_type#7": 1, "attack_uid#2": 68, "char…
   417.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 16}
   422.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 60084, "events#5": [{"frame_id#1": 59562, "seq_in_frame#3": 1, "summon_spawn#17": {"character_id#2": 1002, "inst_id#1": 73624064726741761, "skill_id#…
   422.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 17}
   427.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 60640, "events#5": [{"frame_id#1": 60097, "seq_in_frame#3": 1, "skill_cast#10": {"character_id#4": 70101, "inst_id#1": 7010101, "skill_id#2": 7010100…
   427.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 18}
   427.4s s2c   20454 SC_Achievement_Complete_Notify         {"achievement_id#1": 40102, "finish_time#3": 1797930048854, "progress#2": 1}
   427.7s c2s   10900 CS_Progress_Event_Trigger              {"args#2": ["3230303033"], "event#1": 161}
   427.9s s2c   10912 SC_Unlock_Condition_Update_Ntf         {"unlock_condition_list#1": ["bd85ba0eb1beb90e8dfcf6349d91e0bf01d9d79430addfe0bf01a5b8e0bf018db4e4bf01a9e2b90eeda6debf01f5cddebf01f1d08f13fdf4debf01e5f0e2bf01a5a9e5bf018dddebc6019d82e5bf01ed97e3bf018d…
   427.9s s2c   10901 SC_Progress_Event_Trigger              {"args#3": ["3230303033"]}
   432.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 61186, "events#5": [{"attack_hit#15": {"attack_info_id#3": 3394, "attack_source_id#8": 70101008, "attack_source_type#7": 1, "attack_uid#2": 89, "char…
   432.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 19}
   437.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 61870, "events#5": [{"frame_id#1": 61267, "seq_in_frame#3": 1, "summon_spawn#17": {"character_id#2": 1001, "inst_id#1": 73624064726741760, "skill_id#…
   437.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 20}
   442.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 62482, "events#5": [{"frame_id#1": 62114, "seq_in_frame#3": 1, "summon_spawn#17": {"character_id#2": 1001, "inst_id#1": 73624064726741760, "skill_id#…
   442.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 21}
   447.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 63031, "events#5": [{"attack_hit#15": {"attack_info_id#3": 3394, "attack_source_id#8": 70101001, "attack_source_type#7": 1, "attack_uid#2": 126, "cha…
   447.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 22}
   452.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 63562, "events#5": [{"attack_hit#15": {"attack_info_id#3": 1581, "attack_source_id#8": 10011061, "attack_source_type#7": 1, "attack_uid#2": 137, "cha…
   452.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 23}
   457.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 64099, "events#5": [{"frame_id#1": 63602, "seq_in_frame#3": 2, "skill_cast#10": {"character_id#4": 1001, "inst_id#1": 73624064726741760, "skill_id#2"…
   457.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 24}
   457.5s c2s   22504 CS_InteractState_Update_REQ            {"interact_state#1": {"inst_id#2": 205001001001, "state#3": 20501, "type#1": 1}}
   457.6s s2c   22505 SC_InteractState_Update_RSP            {"interact_state#2": {"inst_id#2": 205001001001, "state#3": 20501, "type#1": 1}}
   458.3s c2s   22504 CS_InteractState_Update_REQ            {"interact_state#1": {"inst_id#2": 205001001001, "state#3": 20501, "type#1": 1}}
   458.4s s2c   22505 SC_InteractState_Update_RSP            {"interact_state#2": {"inst_id#2": 205001001001, "state#3": 20501, "type#1": 1}}
   462.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 64630, "events#5": [{"frame_id#1": 64111, "seq_in_frame#3": 5, "skill_cast#10": {"character_id#4": 1001, "inst_id#1": 73624064726741760, "skill_id#2"…
   462.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 25}
   467.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 65181, "events#5": [{"frame_id#1": 64691, "seq_in_frame#3": 2, "skill_cast#10": {"character_id#4": 1002, "inst_id#1": 73624064726741761, "skill_id#2"…
   467.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 26}
   468.0s c2s   22504 CS_InteractState_Update_REQ            {"interact_state#1": {"inst_id#2": 205001001001, "state#3": 20501, "type#1": 1}}
   468.1s s2c   22505 SC_InteractState_Update_RSP            {"interact_state#2": {"inst_id#2": 205001001001, "state#3": 20501, "type#1": 1}}
   469.4s c2s   22504 CS_InteractState_Update_REQ            {"interact_state#1": {"inst_id#2": 205001001001, "state#3": 20501, "type#1": 1}}
   469.6s s2c   22505 SC_InteractState_Update_RSP            {"interact_state#2": {"inst_id#2": 205001001001, "state#3": 20501, "type#1": 1}}
   472.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 65727, "events#5": [{"frame_id#1": 65186, "seq_in_frame#3": 1, "summon_spawn#17": {"character_id#2": 1002, "inst_id#1": 73624064726741761, "skill_id#…
   472.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 27}
   477.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 66280, "events#5": [{"attack_hit#15": {"attack_info_id#3": 1326, "attack_source_id#8": 10021081, "attack_source_type#7": 1, "attack_uid#2": 213, "cha…
   477.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 28}
   482.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 66829, "events#5": [{"frame_id#1": 66327, "parry_success#24": {"character_id#2": 1002, "inst_id#1": 73624064726741761}, "seq_in_frame#3": 3, "ts_ms#2…
   482.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 29}
   487.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 67352, "events#5": [{"frame_id#1": 66871, "seq_in_frame#3": 2, "skill_cast#10": {"character_id#4": 1001, "inst_id#1": 73624064726741760, "skill_id#2"…
   487.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 30}
   491.8s c2s   22504 CS_InteractState_Update_REQ            {"interact_state#1": {"inst_id#2": 205001001001, "state#3": 20501, "type#1": 1}}
   492.0s s2c   22505 SC_InteractState_Update_RSP            {"interact_state#2": {"inst_id#2": 205001001001, "state#3": 20501, "type#1": 1}}
   492.4s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 67912, "events#5": [{"attack_hit#15": {"attack_info_id#3": 1594, "attack_source_id#8": 10015001, "attack_source_type#7": 1, "attack_uid#2": 249, "cha…
   492.6s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 31}
   497.4s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 68470, "events#5": [{"attack_hit#15": {"attack_info_id#3": 1583, "attack_source_id#8": 10011071, "attack_source_type#7": 1, "attack_uid#2": 259, "cha…
   497.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 32}
   502.4s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 69030, "events#5": [{"frame_id#1": 68485, "seq_in_frame#3": 3, "skill_cast#10": {"character_id#4": 1001, "inst_id#1": 73624064726741760, "skill_id#2"…
   502.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 33}
   502.8s c2s   22504 CS_InteractState_Update_REQ            {"interact_state#1": {"inst_id#2": 205001001001, "state#3": 20501, "type#1": 1}}
   502.9s s2c   22505 SC_InteractState_Update_RSP            {"interact_state#2": {"inst_id#2": 205001001001, "state#3": 20501, "type#1": 1}}
   507.4s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 69593, "events#5": [{"attack_hit#15": {"attack_info_id#3": 1322, "attack_source_id#8": 10021061, "attack_source_type#7": 1, "attack_uid#2": 280, "cha…
   507.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 34}
   512.4s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 70182, "events#5": [{"frame_id#1": 69611, "seq_in_frame#3": 2, "skill_cast#10": {"character_id#4": 1002, "inst_id#1": 73624064726741761, "skill_id#2"…
   512.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 35}
   517.4s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 70887, "events#5": [{"frame_id#1": 70653, "seq_in_frame#3": 1, "summon_spawn#17": {"character_id#2": 1002, "inst_id#1": 73624064726741761, "skill_id#…
   517.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 36}
   522.4s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 71434, "events#5": [{"attack_hit#15": {"attack_info_id#3": 1318, "attack_source_id#8": 10021051, "attack_source_type#7": 1, "attack_uid#2": 359, "cha…
   522.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 37}
   527.4s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 72162, "events#5": [{"frame_id#1": 71512, "seq_in_frame#3": 1, "summon_spawn#17": {"character_id#2": 1002, "inst_id#1": 73624064726741761, "skill_id#…
   527.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 38}
   532.4s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 72725, "events#5": [{"frame_id#1": 72305, "seq_in_frame#3": 1, "summon_spawn#17": {"character_id#2": 1001, "inst_id#1": 73624064726741760, "skill_id#…
   532.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 39}
   537.4s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 73283, "events#5": [{"frame_id#1": 72725, "seq_in_frame#3": 2, "skill_cast#10": {"character_id#4": 1001, "inst_id#1": 73624064726741760, "skill_id#2"…
   537.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 40}
   542.4s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 73841, "events#5": [{"attribute_mutations#5": [{"accepted#8": true, "attribute_type#1": 102, "config_index#10": 1, "operation#2": 6, "source_id#5": 1…
   542.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 41}
   547.4s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 74354, "events#5": [{"attack_hit#15": {"attack_info_id#3": 1605, "attack_source_id#8": 10012002, "attack_source_type#7": 1, "attack_uid#2": 439, "cha…
   547.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 42}
   552.4s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 74896, "events#5": [{"attack_hit#15": {"attack_info_id#3": 3409, "attack_source_id#8": 70101014, "attack_source_name#9": "<redacted>", "attack_source…
   552.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 43}
   557.4s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 75461, "events#5": [{"attribute_mutations#5": [{"accepted#8": true, "attribute_type#1": 301, "config_index#10": 1, "operation#2": 6, "source_id#5": 7…
   557.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 44}
   560.4s c2s   22504 CS_InteractState_Update_REQ            {"interact_state#1": {"inst_id#2": 205001001001, "state#3": 20501, "type#1": 1}}
   560.5s s2c   22505 SC_InteractState_Update_RSP            {"interact_state#2": {"inst_id#2": 205001001001, "state#3": 20501, "type#1": 1}}
   562.4s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 76027, "events#5": [{"attack_hit#15": {"attack_info_id#3": 1316, "attack_source_id#8": 10021041, "attack_source_type#7": 1, "attack_uid#2": 542, "cha…
   562.6s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 45}
   567.4s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 76616, "events#5": [{"deactive_affix#23": {"affix_atom_id#3": 200051, "affix_id#2": 20005, "character_id#4": 70101, "inst_id#1": 7010101}, "frame_id#…
   567.6s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 46}
   572.4s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 77205, "events#5": [{"attribute_mutations#5": [{"accepted#8": true, "attribute_type#1": 343, "config_index#10": 1, "operation#2": 6, "source_id#5": 8…
   572.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 47}
   577.1s c2s   20902 CS_Leave_Battle                        {"anti_cheat_data#17": [{"hash#2": "9d696a4fc1c8de8a479e2f04e7bee2ed905a2659a70d0121ed2e3a6ed5eb1986297227cf61f620933454e5ddcfc4f96a6c7b0dce6ef3e29cb9b8688f5695e652f2556efe0d8c5d44d9ed09ecc128b742", "…
   577.1s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100018600, "progress#3": 1, "task_type#2": 1}
   577.2s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100018801, "progress#3": 1, "task_type#2": 1}
   577.2s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100018800, "progress#3": 1, "task_type#2": 1}
   577.2s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100018901, "progress#3": 1, "task_type#2": 1}
   577.3s s2c   20802 SC_Outside_Attrib_Ntf                  {"data#1": {"attrib_data#2": [{"attrib_type#1": 101, "total_add#4": 10584000, "total_base#2": 43524744}, {"attrib_type#1": 102, "total_add#4": 2334500, "total_base#2": 5082323, "total_multi#3": 4500},…
   577.3s s2c   20802 SC_Outside_Attrib_Ntf                  {"data#1": {"attrib_data#2": [{"attrib_type#1": 101, "total_add#4": 10584000, "total_base#2": 43524744}, {"attrib_type#1": 102, "total_add#4": 2334500, "total_base#2": 5082323, "total_multi#3": 4500},…
   577.3s s2c   20903 SC_Leave_Battle                        {"battle_field_id#4": 1000001, "battle_result#5": 1, "battle_type#3": 4, "battle_uid#2": 73624064726286297}
   577.4s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100018600, "progress#4": 1, "task_type#3": 1}
   577.4s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100018800}, {"action_id#1": 100018801}], "step_id#1": 1000188}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   577.4s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100018801, "progress#4": 1, "task_type#3": 1}
   577.4s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100018900}, {"action_id#1": 100018901}], "step_id#1": 1000189}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   577.4s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100018800, "progress#4": 1, "task_type#3": 1}
   577.4s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100018901, "progress#4": 1, "task_type#3": 1}
   577.4s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 77778, "events#5": [{"deactive_affix#23": {"affix_atom_id#3": 706601, "affix_id#2": 7066, "character_id#4": 1001, "inst_id#1": 73624064726741760}, "f…
   577.6s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 48}
   579.9s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286297, "end_frame#4": 77973, "events#5": [{"battle_end#16": {}, "frame_id#1": 77973, "seq_in_frame#3": 1, "ts_ms#2": 1797930201314}], "segment_id#2": 49, "start_frame#3": …
   580.0s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286297, "segment_id#3": 49}
   580.0s s2c   20454 SC_Achievement_Complete_Notify         {"achievement_id#1": 40108, "finish_time#3": 1797930201435, "progress#2": 1}
   584.9s c2s   20910 CS_Clear_Battle_Data_Req               {"battle_keys#2": ["01"]}
   585.0s s2c   20911 SC_Clear_Battle_Data_Rsp               
   621.2s c2s   10132 CS_Set_Tmp_Team_Req                    {"team_src#2": {}}
   621.4s s2c   23303 SC_TmpCharacter_Del_Ntf                {"list#1": ["80e6d487a696e48201"]}
   621.4s s2c   23303 SC_TmpCharacter_Del_Ntf                {"list#1": ["81e6d487a696e48201"]}
   621.4s s2c   10133 SC_Set_Tmp_Team_Rsp                    {"cur_team#4": {"attrib_data#6": [{"attrib_data#2": [{"attrib_type#1": 101, "total_base#2": 7056000}, {"attrib_type#1": 102, "total_base#2": 428000}, {"attrib_type#1": 103, "total_base#2": 347000}, {"…
   621.4s s2c   20802 SC_Outside_Attrib_Ntf                  {"data#1": {"attrib_data#2": [{"attrib_type#1": 101, "total_base#2": 7056000}, {"attrib_type#1": 102, "total_base#2": 428000}, {"attrib_type#1": 103, "total_base#2": 347000}, {"attrib_type#1": 104, "t…
   622.4s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100018900, "progress#3": 1, "task_type#2": 1}
   622.6s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100018900, "progress#4": 1, "task_type#3": 1}
   622.6s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100019000}], "step_id#1": 1000190}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   622.6s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100019000, "progress#3": 1, "task_type#2": 1}
   622.7s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100019100, "progress#3": 1, "task_type#2": 1}
   622.7s c2s   20000 CS_SavePoint_Unlock                    {"savepoint_id#1": 20500002}
   622.7s c2s   20005 CS_SavePoint_Sync                      {"savepoint_id#1": 20500002}
   622.7s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100019000, "progress#4": 1, "task_type#3": 1}
   622.7s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100019100}], "step_id#1": 1000191}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   622.8s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100019100, "progress#4": 1, "task_type#3": 1}
   622.8s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100019200}], "step_id#1": 1000192}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   622.8s s2c   20001 SC_SavePoint_Unlock                    {"savepoint_id#2": 20500002}
   622.8s s2c   20006 SC_SavePoint_Sync                      {"savepoint_id#2": 20500002}
   631.0s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100019200, "progress#3": 1, "task_type#2": 1}
   631.2s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100019200, "progress#4": 1, "task_type#3": 1}
   631.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100019300}], "step_id#1": 1000193}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   633.6s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100019300, "progress#3": 1, "task_type#2": 1}
   633.6s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100019501, "progress#3": 1, "task_type#2": 1}
   633.6s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100019503, "progress#3": 1, "task_type#2": 1}
   633.6s c2s   10013 CS_Enter_Map                           {"map_id#2": 211001001001, "map_type#3": 0, "next_return_pos#6": 0, "role_id#1": "<redacted>"}
   633.6s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100019504, "progress#3": 1, "task_type#2": 1}
   633.7s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100019300, "progress#4": 1, "task_type#3": 1}
   633.7s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100019500}, {"action_id#1": 100019501}, {"action_id#1": 100019502}, {"action_id#1": 100019503}, {"action_id#1": 100019504}], "step_…
   633.8s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100019501, "progress#4": 1, "task_type#3": 1}
   633.8s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100019503, "progress#4": 1, "task_type#3": 1}
   633.8s s2c   10014 SC_Enter_Map                           {"map_id#3": 211001001001, "map_info#5": {"current_gametime#1": 401, "current_weather#2": 1}, "role_id#2": "<redacted>"}
   633.8s s2c   10017 SC_Map_Ready_Ntf                       {"current_savepoint#4": 20500002, "last_logout_location#3": {"x#1": 1683, "y#2": -109921, "z#3": -9854}, "map_id#1": 211001001001, "unlocked_savepoints#6": ["a49ce309a19ce309a29ce309"]}
   637.8s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100019500, "progress#3": 1, "task_type#2": 1}
   676.9s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100019502, "progress#3": 1, "task_type#2": 1}
   681.4s c2s   10015 CS_Fin_Enter_Map                       {"map_id#2": 211001001001, "map_type#3": 0, "role_id#1": "<redacted>"}
   681.5s s2c   10016 SC_Fin_Enter_Map                       {"current_savepoint#7": 20500002, "last_logout_location#6": {"x#1": 1683, "y#2": -109921, "z#3": -9854}, "map_id#3": 211001001001, "role_id#2": "<redacted>", "role_info#4": {"base_info#1": {"gender#4"…
   681.6s s2c   10744 SC_RedPoint_Update_Notify              {"notify_type#1": 1, "updated_dynamic_red_point_list#3": [{"bussiness_ids#2": ["0302"], "red_point_id#1": 28001}, {"bussiness_ids#2": ["f955"], "red_point_id#1": 7001}, {"bussiness_ids#2": ["ebd3ab058…
   683.9s c2s   20800 CS_Outside_Attrib_Query                
   683.9s c2s   10210 CS_Item_Bag_Get_List                   
   683.9s c2s   23300 CS_TmpCharacter_List_Req               
   683.9s c2s   10120 CS_Character_Teams                     
   683.9s c2s   10300 CS_Task_List                           
   683.9s c2s   10320 CS_Task_Track_Data_Req                 
   683.9s c2s   21500 CS_Patrol_Monster_Req                  
   683.9s c2s   10600 CS_Buff_Sync                           
   683.9s c2s   24520 CS_DisableFunctionList                 
   683.9s c2s   21200 CS_Req_Region_Progress                 
   683.9s c2s   22502 CS_InteractState_All_Data_REQ          
   683.9s c2s   23900 CS_Profile_Full_Data_Req               
   684.0s s2c   10911 SC_Unlock_Data_Get                     {"unlock_condition_list#2": ["bd85ba0ef5df8e31b1beb90e8dfcf6349d91e0bf01d9d79430addfe0bf01a5b8e0bf018db4e4bf01a9e2b90eeda6debf01f5cddebf01f1d08f13fdf4debf01e5f0e2bf01a5a9e5bf018dddebc6019d82e5bf01ed97…
   684.0s s2c   10741 SC_RedPoint_List                       {"dynamic_red_point_list#3": [{"bussiness_ids#2": ["e199cc0a"], "red_point_id#1": 29105}, {"bussiness_ids#2": ["81b6cd0a"], "red_point_id#1": 29109}, {"bussiness_ids#2": ["8c8d06f955"], "red_point_id#…
   684.0s s2c   20801 SC_Outside_Attrib_Query                {"data#2": [{"attrib_data#2": [{"attrib_type#1": 101, "total_base#2": 7056000}, {"attrib_type#1": 102, "total_base#2": 428000}, {"attrib_type#1": 103, "total_base#2": 347000}, {"attrib_type#1": 104, "…
   684.0s s2c   10102 SC_Character_List_Rsp                  {"list#2": [{"character_id#2": 1001, "inst_id#1": 73624064726741249, "level#3": 1}]}
   684.0s s2c   10211 SC_Item_Bag_Get_List                   {"items#1": [{"item_id#1": 11201003, "item_num#2": 5}, {"item_id#1": 12240001, "item_num#2": 5}]}
   684.0s s2c   10501 SC_Talent_Query                        {"infos#2": [{"inst_id#1": 73624064726741249}]}
   684.0s s2c   23301 SC_TmpCharacter_List_Rsp               
   684.0s s2c   10121 SC_Character_Teams                     {"cur_team#3": {"attrib_data#6": [{"attrib_data#2": [{"attrib_type#1": 101, "total_base#2": 7056000}, {"attrib_type#1": 102, "total_base#2": 428000}, {"attrib_type#1": 103, "total_base#2": 347000}, {"…
   684.0s s2c   10301 SC_Task_List                           {"task_data#4": {"finished_tasks#3": [{"task_id#1": 10001, "task_type#2": 1}], "processing_tasks#2": [{"current_step#3": {"actions#2": [{"action_id#1": 90060100}], "step_id#1": 900601}, "is_activated#…
   684.0s s2c   10321 SC_Task_Track_Data_Rsp                 {"tracked#1": [{"task#2": {"task_id#1": 10001, "task_type#2": 1}, "world_map_id#1": 205}]}
   684.0s s2c   21501 SC_Patrol_Monster_Res                  
   684.0s s2c   10205 SC_PlayerAttr_Update_Ntf               {"update_attrs#1": [{"attr_type#1": 2, "value_uint32#3": 19}]}
   684.1s s2c   10601 SC_Buff_Sync                           
   684.1s s2c   10701 SC_Case_Data                           
   684.1s s2c   24521 SC_DisableFunctionList                 {"system_id_list#2": ["9e03"]}
   684.1s s2c   21201 SC_Res_Region_Progress                 
   684.1s s2c   22503 SC_InteractState_All_Data_RSP          {"interact_states#1": [{"inst_id#2": 205001001001, "state#3": 20501, "type#1": 1}]}
   684.1s s2c   10314 SC_Task_Accept_Info_Rsp                {"task_accept_infos#2": [{"task_id#1": 80728, "task_type#2": 1}]}
   684.1s s2c   23901 SC_Profile_Full_Data_Rsp               {"profile_data#2": {"achievement_low_count#17": 4, "character_unlock_count#13": 1, "decoration_id#8": 22240001, "gender#22": 2, "head_frame_id#6": 22220001, "head_icon_id#5": 22210001, "intel_center_l…
   684.7s c2s   20450 CS_Achievement_Query                   
   684.7s c2s   24460 CS_Npc_Pos_Req                         {"map_ids#1": ["a9888f859206"]}
   684.8s c2s   23802 CS_Battle_Verify_Switch_Query_Req      
   684.8s s2c   20451 SC_Achievement_Query                   {"data#2": {"achievement_group_list#2": [{"achievement_group_id#1": 503}, {"achievement_group_id#1": 502}, {"achievement_group_id#1": 501}, {"achievement_group_id#1": 403}, {"achievement_group_id#1": …
   685.0s s2c   24461 SC_Npc_Pos_Res                         {"npcs#2": [{"id#1": 1010001, "pos#2": {"x#1": 16532291, "y#2": 3213783, "z#3": 3212119}, "rot#3": {"y#2": -975}}]}
   685.0s s2c   23803 SC_Battle_Verify_Switch_Query_Rsp      {"report_enabled#1": true}
   685.7s c2s   10322 CS_Task_Track_Req                      {"task#1": {"task_id#1": 11001, "task_type#2": 1}, "world_map_id#2": 211}
   685.8s c2s   10600 CS_Buff_Sync                           
   685.9s s2c   10323 SC_Task_Track_Rsp                      {"task#2": {"task_id#1": 11001, "task_type#2": 1}, "world_map_id#3": 211}
   685.9s s2c   10601 SC_Buff_Sync                           
   686.3s c2s   20000 CS_SavePoint_Unlock                    {"savepoint_id#1": 1010001}
   686.4s s2c   20001 SC_SavePoint_Unlock                    {"savepoint_id#2": 1010001}
   686.8s c2s   20005 CS_SavePoint_Sync                      {"savepoint_id#1": 1010001}
   686.9s s2c   20006 SC_SavePoint_Sync                      {"savepoint_id#2": 1010001}
   707.8s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 110014000, "progress#3": 1, "task_type#2": 1}
   707.9s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1100140000, "progress#3": 1, "task_type#2": 1}
   707.9s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 110014000, "progress#4": 1, "task_type#3": 1}
   707.9s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1100140000}], "step_id#1": 11001400}, "is_activated#4": true, "task_id#1": 11001, "task_type#2": 1}}
   707.9s s2c   10913 SC_Unlock_Feature_Update_Ntf           {"unlock_feature_list#1": [{"feature_id#1": 43}, {"feature_id#1": 36}, {"feature_id#1": 33}, {"feature_id#1": 31}, {"feature_id#1": 27}, {"feature_id#1": 19}, {"feature_id#1": 18}, {"feature_id#1": 10…
   707.9s s2c   10913 SC_Unlock_Feature_Update_Ntf           {"unlock_feature_list#1": [{"feature_id#1": 43}, {"feature_id#1": 36}, {"feature_id#1": 33}, {"feature_id#1": 31}, {"feature_id#1": 27}, {"feature_id#1": 19}, {"feature_id#1": 18}, {"feature_id#1": 10…
   707.9s s2c   10912 SC_Unlock_Condition_Update_Ntf         {"unlock_condition_list#1": ["f5bee3bf018dc3dfbf0195eadfbf01858de4bf0195dbe4bf01859cdfbf01ed97e3bf019d82e5bf018dddebc601a5a9e5bf01e5f0e2bf01fdf4debf01f1d08f13f5cddebf018de3b90eeda6debf01a9e2b90e8db4e4…
   708.0s s2c   10744 SC_RedPoint_Update_Notify              {"notify_type#1": 1, "updated_dynamic_red_point_list#3": [{"bussiness_ids#2": ["b19fed0e"], "red_point_id#1": 15001}]}
   708.0s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1100140000, "progress#4": 1, "task_type#3": 1}
   708.0s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 110010500}], "step_id#1": 1100105}, "is_activated#4": true, "task_id#1": 11001, "task_type#2": 1}}
   719.8s c2s   23930 CS_Player_Level_Reward_Data_Req        
   719.9s s2c   23931 SC_Player_Level_Reward_Data_Rsp        {"nodes#2": [{"level#1": 1, "state#3": 2}, {"level#1": 2, "state#3": 2}, {"level#1": 3, "state#3": 2}, {"level#1": 4, "state#3": 1}, {"level#1": 5, "state#3": 1}, {"level#1": 6, "state#3": 1}, {"level…
   722.7s c2s   23932 CS_Player_Level_Reward_Claim_Req       
   722.8s s2c   10404 SC_Money_Update                        {"amount#3": 44000, "type#2": 1}
   722.8s s2c   10404 SC_Money_Update                        {"amount#3": 46000, "type#2": 1}
   722.8s s2c   10404 SC_Money_Update                        {"amount#3": 48000, "type#2": 1}
   722.8s s2c   10212 SC_Item_Bag_Change_Ntf                 {"items#2": [{"is_new#3": true, "item_id#1": 11201002, "item_num#2": 2}, {"is_new#3": true, "item_id#1": 12230001, "item_num#2": 2}, {"is_new#3": true, "item_id#1": 21900001, "item_num#2": 1}], "reaso…
   722.8s s2c   10217 SC_Award_Show_Ntf                      {"items#1": [{"is_new#3": true, "item_count#2": 2, "item_id#1": 11201002}, {"item_count#2": 2000, "item_id#1": 1}, {"is_new#3": true, "item_count#2": 2, "item_id#1": 12230001}, {"item_count#2": 2000, …
   722.8s s2c   10744 SC_RedPoint_Update_Notify              {"notify_type#1": 1, "updated_dynamic_red_point_list#3": [{"bussiness_ids#2": ["ead3ab05f1baea05e1d5b80a"], "red_point_id#1": 3004}]}
   722.8s s2c   23933 SC_Player_Level_Reward_Claim_Rsp       {"claimed_levels#2": ["010203"]}
   723.0s s2c   10744 SC_RedPoint_Update_Notify              {"notify_type#1": 2, "updated_dynamic_red_point_list#3": [{"bussiness_ids#2": ["010203"], "red_point_id#1": 28001}]}
   734.0s c2s   20450 CS_Achievement_Query                   
   734.2s s2c   20451 SC_Achievement_Query                   {"data#2": {"achievement_group_list#2": [{"achievement_group_id#1": 503}, {"achievement_group_id#1": 502}, {"achievement_group_id#1": 501}, {"achievement_group_id#1": 403}, {"achievement_group_id#1": …
   737.5s c2s   20452 CS_Achievement_Claim_Reward            {"all_achievement_ids#1": ["a6b902"]}
   737.7s s2c   10404 SC_Money_Update                        {"amount#3": 57, "type#2": 3}
   737.7s s2c   10217 SC_Award_Show_Ntf                      {"items#1": [{"item_count#2": 5, "item_id#1": 770002}], "source#3": 16, "type#2": 1}
   737.7s s2c   20453 SC_Achievement_Claim_Reward            {"all_achievement_ids#2": ["a6b902"]}
   739.4s c2s   20452 CS_Achievement_Claim_Reward            {"all_achievement_ids#1": ["acb902"]}
   739.5s s2c   10404 SC_Money_Update                        {"amount#3": 62, "type#2": 3}
   739.5s s2c   10217 SC_Award_Show_Ntf                      {"items#1": [{"item_count#2": 5, "item_id#1": 770002}], "source#3": 16, "type#2": 1}
   739.5s s2c   20453 SC_Achievement_Claim_Reward            {"all_achievement_ids#2": ["acb902"]}
   741.1s c2s   20452 CS_Achievement_Claim_Reward            {"all_achievement_ids#1": ["adb902"]}
   741.2s s2c   10404 SC_Money_Update                        {"amount#3": 67, "type#2": 3}
   741.2s s2c   10217 SC_Award_Show_Ntf                      {"items#1": [{"item_count#2": 5, "item_id#1": 770002}], "source#3": 16, "type#2": 1}
   741.2s s2c   20453 SC_Achievement_Claim_Reward            {"all_achievement_ids#2": ["adb902"]}
   743.7s c2s   20452 CS_Achievement_Claim_Reward            {"all_achievement_ids#1": ["f54e"]}
   743.9s s2c   10404 SC_Money_Update                        {"amount#3": 72, "type#2": 3}
   743.9s s2c   10217 SC_Award_Show_Ntf                      {"items#1": [{"item_count#2": 5, "item_id#1": 770002}], "source#3": 16, "type#2": 1}
   743.9s s2c   20453 SC_Achievement_Claim_Reward            {"all_achievement_ids#2": ["f54e"]}
   744.0s s2c   10744 SC_RedPoint_Update_Notify              {"notify_type#1": 2, "updated_static_red_point_list#2": ["d40f"]}
   750.6s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 110010500, "progress#3": 1, "task_type#2": 1}
   750.7s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1100111600, "progress#3": 1, "task_type#2": 1}
   750.8s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 110010500, "progress#4": 1, "task_type#3": 1}
   750.8s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1100111600}], "step_id#1": 11001116}, "is_activated#4": true, "task_id#1": 11001, "task_type#2": 1}}
   750.8s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1100111400, "progress#3": 1, "task_type#2": 1}
   750.9s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1100111600, "progress#4": 1, "task_type#3": 1}
   750.9s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1100111400}], "step_id#1": 11001114}, "is_activated#4": true, "task_id#1": 11001, "task_type#2": 1}}
   751.0s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1100111400, "progress#4": 1, "task_type#3": 1}
   751.0s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1100112600}], "step_id#1": 11001126}, "is_activated#4": true, "task_id#1": 11001, "task_type#2": 1}}
   753.9s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1100112600, "progress#3": 1, "task_type#2": 1}
   754.0s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 110010600, "progress#3": 1, "task_type#2": 1}
   754.0s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1100112600, "progress#4": 1, "task_type#3": 1}
   754.0s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 110010600}], "step_id#1": 1100106}, "is_activated#4": true, "task_id#1": 11001, "task_type#2": 1}}
   754.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 110010000}], "step_id#1": 1100100}, "is_activated#4": true, "task_id#1": 11000, "task_type#2": 1}}
   754.2s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 110010600, "progress#4": 1, "task_type#3": 1}
   754.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 110016000}], "step_id#1": 1100160}, "is_activated#4": true, "task_id#1": 11001, "task_type#2": 1}}
   754.2s s2c   10913 SC_Unlock_Feature_Update_Ntf           {"unlock_feature_list#1": [{"feature_id#1": 44}, {"feature_id#1": 43}, {"feature_id#1": 36}, {"feature_id#1": 33}, {"feature_id#1": 31}, {"feature_id#1": 27}, {"feature_id#1": 19}, {"feature_id#1": 18…
   754.2s s2c   10913 SC_Unlock_Feature_Update_Ntf           {"unlock_feature_list#1": [{"feature_id#1": 44}, {"feature_id#1": 43}, {"feature_id#1": 36}, {"feature_id#1": 33}, {"feature_id#1": 31}, {"feature_id#1": 27}, {"feature_id#1": 19}, {"feature_id#1": 18…
   754.2s s2c   10744 SC_RedPoint_Update_Notify              {"notify_type#1": 1, "updated_dynamic_red_point_list#3": [{"bussiness_ids#2": ["f855"], "red_point_id#1": 7001}]}
   754.4s s2c   10912 SC_Unlock_Condition_Update_Ntf         {"unlock_condition_list#1": ["f5bee3bf018dc3dfbf0195eadfbf01858de4bf0195dbe4bf01859cdfbf01ed97e3bf019d82e5bf018dddebc601a5a9e5bf01e5f0e2bf01fdf4debf01f1d08f13f5cddebf018de3b90eeda6debf01a9e2b90e8db4e4…
   754.4s s2c   10912 SC_Unlock_Condition_Update_Ntf         {"unlock_condition_list#1": ["c9b6b90ef5bee3bf018dc3dfbf0195eadfbf01858de4bf0195dbe4bf01859cdfbf01ed97e3bf019d82e5bf018dddebc601a5a9e5bf01e5f0e2bf01fdf4debf01f1d08f13f5cddebf018de3b90eeda6debf01a9e2b9…
   756.4s s2c   10404 SC_Money_Update                        {"amount#3": 73, "type#2": 3}
   756.4s s2c   10217 SC_Award_Show_Ntf                      {"items#1": [{"item_count#2": 1, "item_id#1": 770002}], "source#3": 34, "type#2": 1}
   757.6s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 110010000, "progress#3": 1, "task_type#2": 1}
   757.8s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 110010000, "progress#4": 1, "task_type#3": 1}
   757.8s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 2, "updated_data#1": {"task_id#1": 11000, "task_type#2": 1}}
   757.9s s2c   10744 SC_RedPoint_Update_Notify              {"notify_type#1": 2, "updated_dynamic_red_point_list#3": [{"bussiness_ids#2": ["f855"], "red_point_id#1": 7001}]}
   759.3s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 110016000, "progress#3": 1, "task_type#2": 1}
   759.4s c2s   10900 CS_Progress_Event_Trigger              {"args#2": ["31303032"], "event#1": 161}
   759.4s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1100111700, "progress#3": 1, "task_type#2": 1}
   759.5s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 110016000, "progress#4": 1, "task_type#3": 1}
   759.5s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1100111700}], "step_id#1": 11001117}, "is_activated#4": true, "task_id#1": 11001, "task_type#2": 1}}
   759.5s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 110011000, "progress#3": 1, "task_type#2": 1}
   759.6s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 110011100, "progress#3": 1, "task_type#2": 1}
   759.6s s2c   10913 SC_Unlock_Feature_Update_Ntf           {"unlock_feature_list#1": [{"feature_id#1": 44}, {"feature_id#1": 43}, {"feature_id#1": 36}, {"feature_id#1": 33}, {"feature_id#1": 31}, {"feature_id#1": 27}, {"feature_id#1": 19}, {"feature_id#1": 18…
   759.6s s2c   10901 SC_Progress_Event_Trigger              {"args#3": ["31303032"]}
   759.6s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1100111700, "progress#4": 1, "task_type#3": 1}
   759.6s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 110011000}], "step_id#1": 1100110}, "is_activated#4": true, "task_id#1": 11001, "task_type#2": 1}}
   759.7s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 110011000, "progress#4": 1, "task_type#3": 1}
   759.7s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 110011100}], "step_id#1": 1100111}, "is_activated#4": true, "task_id#1": 11001, "task_type#2": 1}}
   759.7s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 110011100, "progress#4": 1, "task_type#3": 1}
   759.7s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1100112100}], "step_id#1": 11001121}, "is_activated#4": true, "task_id#1": 11001, "task_type#2": 1}}
   764.0s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1100112100, "progress#3": 1, "task_type#2": 1}
   764.1s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 110011300, "progress#3": 1, "task_type#2": 1}
   764.1s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1100112100, "progress#4": 1, "task_type#3": 1}
   764.1s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 110011300}], "step_id#1": 1100113}, "is_activated#4": true, "task_id#1": 11001, "task_type#2": 1}}
   764.3s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 110011300, "progress#4": 1, "task_type#3": 1}
   764.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1100100300}], "step_id#1": 11001003}, "is_activated#4": true, "task_id#1": 11001, "task_type#2": 1}}
   765.2s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1100100300, "progress#3": 1, "task_type#2": 1}
   765.3s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1100100300, "progress#4": 1, "task_type#3": 1}
   765.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1100100400}], "step_id#1": 11001004}, "is_activated#4": true, "task_id#1": 11001, "task_type#2": 1}}
   784.4s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1100100400, "progress#3": 1, "task_type#2": 1}
   784.5s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 110011200, "progress#3": 1, "task_type#2": 1}
   784.6s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1100100400, "progress#4": 1, "task_type#3": 1}
   784.6s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 110011200}], "step_id#1": 1100112}, "is_activated#4": true, "task_id#1": 11001, "task_type#2": 1}}
   784.7s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 110011200, "progress#4": 1, "task_type#3": 1}
   784.7s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1100111200}], "step_id#1": 11001112}, "is_activated#4": true, "task_id#1": 11001, "task_type#2": 1}}
   786.0s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1100111200, "progress#3": 1, "task_type#2": 1}
   786.1s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1100111200, "progress#4": 1, "task_type#3": 1}
   786.1s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 110011400}], "step_id#1": 1100114}, "is_activated#4": true, "task_id#1": 11001, "task_type#2": 1}}
   786.1s s2c   10913 SC_Unlock_Feature_Update_Ntf           {"unlock_feature_list#1": [{"feature_id#1": 44}, {"feature_id#1": 43}, {"feature_id#1": 36}, {"feature_id#1": 33}, {"feature_id#1": 31}, {"feature_id#1": 27}, {"feature_id#1": 19}, {"feature_id#1": 18…
   786.1s s2c   10913 SC_Unlock_Feature_Update_Ntf           {"unlock_feature_list#1": [{"feature_id#1": 44}, {"feature_id#1": 43}, {"feature_id#1": 36}, {"feature_id#1": 33}, {"feature_id#1": 31}, {"feature_id#1": 27}, {"feature_id#1": 19}, {"feature_id#1": 18…
   786.1s s2c   10912 SC_Unlock_Condition_Update_Ntf         {"unlock_condition_list#1": ["c5eac38f01c9b6b90ef5bee3bf018dc3dfbf0195eadfbf01858de4bf0195dbe4bf01859cdfbf01ed97e3bf019d82e5bf018dddebc601a5a9e5bf01e5f0e2bf01fdf4debf01f1d08f13f5cddebf018de3b90eeda6de…
   791.9s s2c   10404 SC_Money_Update                        {"amount#3": 74, "type#2": 3}
   791.9s s2c   10217 SC_Award_Show_Ntf                      {"items#1": [{"item_count#2": 1, "item_id#1": 770002}], "source#3": 34, "type#2": 1}
   801.2s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 110011400, "progress#3": 1, "task_type#2": 1}
   801.3s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 110011400, "progress#4": 1, "task_type#3": 1}
   801.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 110011500}], "step_id#1": 1100115}, "is_activated#4": true, "task_id#1": 11001, "task_type#2": 1}}
   804.3s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 110011500, "progress#3": 1, "task_type#2": 1}
   804.4s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 110011601, "progress#3": 1, "task_type#2": 1}
   804.4s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 110011602, "progress#3": 1, "task_type#2": 1}
   804.4s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 110011500, "progress#4": 1, "task_type#3": 1}
   804.4s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 110011600}, {"action_id#1": 110011601}, {"action_id#1": 110011602}, {"action_id#1": 110011603}], "step_id#1": 1100116}, "is_activat…
   804.5s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 110011601, "progress#4": 1, "task_type#3": 1}
   804.5s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 110011602, "progress#4": 1, "task_type#3": 1}
   820.2s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 110011600, "progress#3": 1, "task_type#2": 1}
   820.3s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 110011600, "progress#4": 1, "task_type#3": 1}
   832.4s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 110011603, "progress#3": 1, "task_type#2": 1}
   832.5s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 110011603, "progress#4": 1, "task_type#3": 1}
   832.5s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 110011700}], "step_id#1": 1100117}, "is_activated#4": true, "task_id#1": 11001, "task_type#2": 1}}
   832.5s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 110011700, "progress#3": 1, "task_type#2": 1}
   832.6s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1100100100, "progress#3": 1, "task_type#2": 1}
   832.7s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 110011700, "progress#4": 1, "task_type#3": 1}
   832.7s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1100100100}], "step_id#1": 11001001}, "is_activated#4": true, "task_id#1": 11001, "task_type#2": 1}}
   832.8s s2c   10217 SC_Award_Show_Ntf                      {"items#1": [{"is_new#3": true, "item_count#2": 1, "item_id#1": 11041006}, {"is_new#3": true, "item_count#2": 1, "item_id#1": 22210007}], "source#3": 10, "type#2": 1}
   832.8s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1100100100, "progress#4": 1, "task_type#3": 1}
   832.8s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1100100200}], "step_id#1": 11001002}, "is_activated#4": true, "task_id#1": 11001, "task_type#2": 1}}
   832.8s s2c   20802 SC_Outside_Attrib_Ntf                  {"data#1": {"attrib_data#2": [{"attrib_type#1": 101, "total_base#2": 6912000}, {"attrib_type#1": 102, "total_base#2": 349000}, {"attrib_type#1": 103, "total_base#2": 354000}, {"attrib_type#1": 104, "t…
   832.8s s2c   10912 SC_Unlock_Condition_Update_Ntf         {"unlock_condition_list#1": ["c5eac38f01fdaaf734c9b6b90ef5bee3bf018dc3dfbf0195eadfbf01858de4bf0195dbe4bf01859cdfbf01ed97e3bf019d82e5bf018dddebc601a5a9e5bf01e5f0e2bf01fdf4debf01f1d08f13f5cddebf018de3b9…
   832.8s s2c   10913 SC_Unlock_Feature_Update_Ntf           {"unlock_feature_list#1": [{"feature_id#1": 44}, {"feature_id#1": 43}, {"feature_id#1": 36}, {"feature_id#1": 33}, {"feature_id#1": 31}, {"feature_id#1": 27}, {"feature_id#1": 19}, {"feature_id#1": 18…
   832.8s s2c   10744 SC_RedPoint_Update_Notify              {"notify_type#1": 1, "updated_dynamic_red_point_list#3": [{"bussiness_ids#2": ["ceaf12"], "red_point_id#1": 6005}, {"bussiness_ids#2": ["d7cbcb0a"], "red_point_id#1": 29103}]}
   853.4s s2c   20802 SC_Outside_Attrib_Ntf                  {"data#1": {"attrib_data#2": [{"attrib_type#1": 101, "total_base#2": 6912000}, {"attrib_type#1": 102, "total_base#2": 349000}, {"attrib_type#1": 103, "total_base#2": 354000}, {"attrib_type#1": 104, "t…
   859.8s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1100100200, "progress#3": 1, "task_type#2": 1}
   859.9s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1100112300, "progress#3": 1, "task_type#2": 1}
   859.9s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1100100200, "progress#4": 1, "task_type#3": 1}
   859.9s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1100112300}], "step_id#1": 11001123}, "is_activated#4": true, "task_id#1": 11001, "task_type#2": 1}}
   860.1s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1100112300, "progress#4": 1, "task_type#3": 1}
   860.1s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1100112200}], "step_id#1": 11001122}, "is_activated#4": true, "task_id#1": 11001, "task_type#2": 1}}
   861.2s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1100112200, "progress#3": 1, "task_type#2": 1}
   861.3s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1100112200, "progress#4": 1, "task_type#3": 1}
   861.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1100112400}], "step_id#1": 11001124}, "is_activated#4": true, "task_id#1": 11001, "task_type#2": 1}}
   861.3s s2c   10912 SC_Unlock_Condition_Update_Ntf         {"unlock_condition_list#1": ["c5eac38f01fdaaf734c9b6b90ef5bee3bf018dc3dfbf019de780900195eadfbf01858de4bf0195dbe4bf01859cdfbf01ed97e3bf019d82e5bf018dddebc601a5a9e5bf01e5f0e2bf01fdf4debf01f1d08f13f5cdde…
   862.0s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1100112400, "progress#3": 1, "task_type#2": 1}
   862.1s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1100111900, "progress#3": 1, "task_type#2": 1}
   862.1s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1100112400, "progress#4": 1, "task_type#3": 1}
   862.1s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1100111900}], "step_id#1": 11001119}, "is_activated#4": true, "task_id#1": 11001, "task_type#2": 1}}
   862.2s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1100111300, "progress#3": 1, "task_type#2": 1}
   862.2s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1100112500, "progress#3": 1, "task_type#2": 1}
   862.3s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1100111900, "progress#4": 1, "task_type#3": 1}
   862.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1100111300}], "step_id#1": 11001113}, "is_activated#4": true, "task_id#1": 11001, "task_type#2": 1}}
   862.3s s2c   10913 SC_Unlock_Feature_Update_Ntf           {"unlock_feature_list#1": [{"feature_id#1": 44}, {"feature_id#1": 43}, {"feature_id#1": 36}, {"feature_id#1": 33}, {"feature_id#1": 31}, {"feature_id#1": 27}, {"feature_id#1": 20}, {"feature_id#1": 19…
   862.3s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1100111800, "progress#3": 1, "task_type#2": 1}
   862.4s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1100111300, "progress#4": 1, "task_type#3": 1}
   862.4s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1100112500}], "step_id#1": 11001125}, "is_activated#4": true, "task_id#1": 11001, "task_type#2": 1}}
   862.4s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1100112500, "progress#4": 1, "task_type#3": 1}
   862.4s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1100111800}], "step_id#1": 11001118}, "is_activated#4": true, "task_id#1": 11001, "task_type#2": 1}}
   862.5s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1100111800, "progress#4": 1, "task_type#3": 1}
   862.5s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 110011800}], "step_id#1": 1100118}, "is_activated#4": true, "task_id#1": 11001, "task_type#2": 1}}
   862.5s s2c   10912 SC_Unlock_Condition_Update_Ntf         {"unlock_condition_list#1": ["c5eac38f01fdaaf734c9b6b90ef5bee3bf018dc3dfbf019de780900195eadfbf01858de4bf0195dbe4bf01859cdfbf01ed97e3bf019d82e5bf018dddebc601a5a9e5bf01e5f0e2bf01fdf4debf01f1d08f13f5cdde…
   865.0s s2c   10404 SC_Money_Update                        {"amount#3": 75, "type#2": 3}
   865.0s s2c   10217 SC_Award_Show_Ntf                      {"items#1": [{"item_count#2": 1, "item_id#1": 770002}], "source#3": 34, "type#2": 1}
   869.3s c2s   10900 CS_Progress_Event_Trigger              {"event#1": 102}
   869.4s s2c   10901 SC_Progress_Event_Trigger              
   874.7s c2s   20900 CS_Enter_Battle                        {"battle_field_id#2": 1040102, "battle_play_id#6": 1040102, "battle_type#1": 1}
   874.8s s2c   20901 SC_Enter_Battle                        {"battle_field_id#4": 1040102, "battle_type#3": 1, "battle_uid#2": 73624064726286554, "random_seed#5": 1642844264}
   874.9s c2s   20906 CS_Start_Battle                        {"battle_field_id#3": 1040102, "battle_type#2": 1, "battle_uid#1": 73624064726286554}
   874.9s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 110011800, "progress#3": 1, "task_type#2": 1}
   875.0s s2c   20907 SC_Start_Battle                        {"battle_field_id#4": 1040102, "battle_type#3": 1, "battle_uid#2": 73624064726286554}
   875.1s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 110011800, "progress#4": 1, "task_type#3": 1}
   875.1s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1100118000}], "step_id#1": 11001180}, "is_activated#4": true, "task_id#1": 11001, "task_type#2": 1}}
   879.4s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286554, "end_frame#4": 109239, "segment_id#2": 1, "start_frame#3": 108814, "state#6": {"characters#4": [{"attrib_data#2": [{"attrib_type#1": 1, "value#2": 7056000}, {"attri…
   879.6s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286554, "segment_id#3": 1}
   880.0s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1100118000, "progress#3": 1, "task_type#2": 1}
   880.1s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 110011901, "progress#3": 1, "task_type#2": 1}
   880.1s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1100118000, "progress#4": 1, "task_type#3": 1}
   880.1s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 110011900}, {"action_id#1": 110011901}], "step_id#1": 1100119}, "is_activated#4": true, "task_id#1": 11001, "task_type#2": 1}}
   880.3s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 110011901, "progress#4": 1, "task_type#3": 1}
   884.4s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286554, "end_frame#4": 109661, "events#5": [{"add_affix#12": {"affix_atom_ids#3": ["919b0c939b0c"], "affix_id#2": 20008, "character_id#4": 36004, "inst_id#1": 3600401}, "fr…
   884.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286554, "segment_id#3": 2}
   886.8s c2s   10900 CS_Progress_Event_Trigger              {"args#2": ["3230303039"], "event#1": 161}
   886.9s s2c   10912 SC_Unlock_Condition_Update_Ntf         {"unlock_condition_list#1": ["c5eac38f01fdaaf734c9b6b90ef5bee3bf018dc3dfbf019de780900195eadfbf01858de4bf0195dbe4bf01859cdfbf01ed97e3bf019d82e5bf018dddebc601a5a9e5bf01e5f0e2bf01fdf4debf01f1d08f13f5cdde…
   886.9s s2c   10901 SC_Progress_Event_Trigger              {"args#3": ["3230303039"]}
   889.4s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286554, "end_frame#4": 110106, "events#5": [{"frame_id#1": 109686, "seq_in_frame#3": 2, "skill_cast#10": {"character_id#4": 1001, "inst_id#1": 73624064726741249, "skill_id#…
   889.6s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286554, "segment_id#3": 3}
   894.4s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286554, "end_frame#4": 110540, "events#5": [{"frame_id#1": 110129, "seq_in_frame#3": 2, "skill_cast#10": {"character_id#4": 1001, "inst_id#1": 73624064726741249, "skill_id#…
   894.6s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286554, "segment_id#3": 4}
   899.5s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286554, "end_frame#4": 110998, "events#5": [{"attack_hit#15": {"attack_info_id#3": 1594, "attack_source_id#8": 10015001, "attack_source_type#7": 1, "attack_uid#2": 32, "cha…
   899.6s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286554, "segment_id#3": 5}
   904.5s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286554, "end_frame#4": 111438, "events#5": [{"attack_hit#15": {"attack_info_id#3": 1446, "attack_source_id#8": 10062002, "attack_source_type#7": 1, "attack_uid#2": 38, "cha…
   904.6s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286554, "segment_id#3": 6}
   909.5s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286554, "end_frame#4": 111870, "events#5": [{"attack_hit#15": {"attack_info_id#3": 1450, "attack_source_id#8": 10062002, "attack_source_type#7": 1, "attack_uid#2": 58, "cha…
   909.6s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286554, "segment_id#3": 7}
   914.5s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286554, "end_frame#4": 112299, "events#5": [{"attack_hit#15": {"attack_info_id#3": 1570, "attack_source_id#8": 10011021, "attack_source_type#7": 1, "attack_uid#2": 72, "cha…
   914.6s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286554, "segment_id#3": 8}
   917.2s c2s   20902 CS_Leave_Battle                        {"anti_cheat_data#17": [{"hash#2": "1f7e566eaaaf1d947014dc8b62dc34bcf56821b5e91779223849a65516adab4ad11be78af5e78e5506ff7da1e0fdcd8e799bcc58ab7c6c78778332896aeb5f69", "id#1": 4}], "battle_end_info#7":…
   917.2s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 110011900, "progress#3": 1, "task_type#2": 1}
   917.3s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 110012000, "progress#3": 1, "task_type#2": 1}
   917.3s s2c   20802 SC_Outside_Attrib_Ntf                  {"data#1": {"attrib_data#2": [{"attrib_type#1": 101, "total_base#2": 7056000}, {"attrib_type#1": 102, "total_base#2": 428000}, {"attrib_type#1": 103, "total_base#2": 347000}, {"attrib_type#1": 104, "t…
   917.3s s2c   20802 SC_Outside_Attrib_Ntf                  {"data#1": {"attrib_data#2": [{"attrib_type#1": 101, "total_base#2": 6912000}, {"attrib_type#1": 102, "total_base#2": 349000}, {"attrib_type#1": 103, "total_base#2": 354000}, {"attrib_type#1": 104, "t…
   917.3s s2c   20903 SC_Leave_Battle                        {"battle_field_id#4": 1040102, "battle_result#5": 1, "battle_type#3": 1, "battle_uid#2": 73624064726286554}
   917.3s c2s   10013 CS_Enter_Map                           {"map_id#2": 100001001001, "map_type#3": 0, "next_return_pos#6": 0, "role_id#1": "<redacted>"}
   917.3s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 110012101, "progress#3": 1, "task_type#2": 1}
   917.4s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 110011900, "progress#4": 1, "task_type#3": 1}
   917.4s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 110012000}], "step_id#1": 1100120}, "is_activated#4": true, "task_id#1": 11001, "task_type#2": 1}}
   917.4s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 110012000, "progress#4": 1, "task_type#3": 1}
   917.4s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 110012100}, {"action_id#1": 110012101}], "step_id#1": 1100121}, "is_activated#4": true, "task_id#1": 11001, "task_type#2": 1}}
   917.4s s2c   10205 SC_PlayerAttr_Update_Ntf               {"update_attrs#1": [{"attr_type#1": 2, "value_uint32#3": 10}]}
   917.6s s2c   10014 SC_Enter_Map                           {"map_id#3": 100001001001, "map_info#5": {"current_gametime#1": 1020, "current_weather#2": 3}, "role_id#2": "<redacted>"}
   917.6s s2c   10017 SC_Map_Ready_Ntf                       {"current_savepoint#4": 1010001, "last_logout_location#3": {"x#1": 154971, "y#2": 40098, "z#3": 32216}, "map_id#1": 100001001001, "unlocked_savepoints#6": ["a49ce309a19ce309a29ce309d1d23d"]}
   923.0s c2s   20910 CS_Clear_Battle_Data_Req               {"battle_keys#2": ["02"]}
   931.0s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 110012100, "progress#3": 1, "task_type#2": 1}
   931.7s c2s   10015 CS_Fin_Enter_Map                       {"map_id#2": 100001001001, "map_type#3": 0, "role_id#1": "<redacted>"}
   931.8s s2c   10016 SC_Fin_Enter_Map                       {"current_savepoint#7": 1010001, "last_logout_location#6": {"x#1": 154971, "y#2": 40098, "z#3": 32216}, "map_id#3": 100001001001, "role_id#2": "<redacted>", "role_info#4": {"base_info#1": {"gender#4":…
   932.0s s2c   10744 SC_RedPoint_Update_Notify              {"notify_type#1": 1, "updated_dynamic_red_point_list#3": [{"bussiness_ids#2": ["ee07"], "red_point_id#1": 19002}, {"bussiness_ids#2": ["060504"], "red_point_id#1": 28001}, {"bussiness_ids#2": ["9ae306…
   933.9s c2s   20800 CS_Outside_Attrib_Query                
   933.9s c2s   10210 CS_Item_Bag_Get_List                   
   933.9s c2s   23300 CS_TmpCharacter_List_Req               
   933.9s c2s   10120 CS_Character_Teams                     
   933.9s c2s   10300 CS_Task_List                           
   933.9s c2s   10320 CS_Task_Track_Data_Req                 
   933.9s c2s   21500 CS_Patrol_Monster_Req                  
   933.9s c2s   10600 CS_Buff_Sync                           
   933.9s c2s   24520 CS_DisableFunctionList                 
   933.9s c2s   21200 CS_Req_Region_Progress                 
   933.9s c2s   22502 CS_InteractState_All_Data_REQ          
   933.9s c2s   23900 CS_Profile_Full_Data_Req               
   934.0s s2c   10911 SC_Unlock_Data_Get                     {"unlock_condition_list#2": ["f6df8e31c5eac38f01fdaaf734c9b6b90ef5bee3bf018dc3dfbf019de780900195eadfbf01858de4bf0195dbe4bf01859cdfbf01ed97e3bf019d82e5bf018dddebc601a5a9e5bf01e5f0e2bf01fdf4debf01f1d08f…
   934.0s s2c   10741 SC_RedPoint_List                       {"dynamic_red_point_list#3": [{"bussiness_ids#2": ["e199cc0a"], "red_point_id#1": 29105}, {"bussiness_ids#2": ["81b6cd0a"], "red_point_id#1": 29109}, {"bussiness_ids#2": ["8c8d06fa55b6c002f9c605fbc605…
   934.0s s2c   20801 SC_Outside_Attrib_Query                {"data#2": [{"attrib_data#2": [{"attrib_type#1": 101, "total_base#2": 7056000}, {"attrib_type#1": 102, "total_base#2": 428000}, {"attrib_type#1": 103, "total_base#2": 347000}, {"attrib_type#1": 104, "…
   934.0s s2c   10102 SC_Character_List_Rsp                  {"list#2": [{"character_id#2": 1001, "inst_id#1": 73624064726741249, "level#3": 1}, {"character_id#2": 1006, "inst_id#1": 73624064726742916, "level#3": 1}]}
   934.0s s2c   10211 SC_Item_Bag_Get_List                   {"items#1": [{"item_id#1": 11201003, "item_num#2": 10}, {"item_id#1": 12240001, "item_num#2": 10}, {"item_id#1": 11201002, "item_num#2": 2}, {"item_id#1": 12230001, "item_num#2": 2}, {"item_id#1": 219…
   934.0s s2c   10501 SC_Talent_Query                        {"infos#2": [{"inst_id#1": 73624064726741249}, {"inst_id#1": 73624064726742916}]}
   934.0s s2c   23301 SC_TmpCharacter_List_Rsp               
   934.0s s2c   10121 SC_Character_Teams                     {"cur_team#3": {"attrib_data#6": [{"attrib_data#2": [{"attrib_type#1": 101, "total_base#2": 7056000}, {"attrib_type#1": 102, "total_base#2": 428000}, {"attrib_type#1": 103, "total_base#2": 347000}, {"…
   934.0s s2c   10301 SC_Task_List                           {"task_data#4": {"finished_tasks#3": [{"task_id#1": 10001, "task_type#2": 1}, {"task_id#1": 11000, "task_type#2": 1}, {"task_id#1": 11001, "task_type#2": 1}], "processing_tasks#2": [{"current_step#3":…
   934.0s s2c   10321 SC_Task_Track_Data_Rsp                 {"tracked#1": [{"task#2": {"task_id#1": 10001, "task_type#2": 1}, "world_map_id#1": 205}, {"task#2": {"task_id#1": 11001, "task_type#2": 1}, "world_map_id#1": 211}]}
   934.0s s2c   21501 SC_Patrol_Monster_Res                  
   934.0s s2c   10205 SC_PlayerAttr_Update_Ntf               {"update_attrs#1": [{"attr_type#1": 2, "value_uint32#3": 6}]}
   934.1s s2c   10601 SC_Buff_Sync                           
   934.1s s2c   10701 SC_Case_Data                           
   934.1s s2c   24521 SC_DisableFunctionList                 {"system_id_list#2": ["9e03"]}
   934.1s s2c   21201 SC_Res_Region_Progress                 
   934.1s s2c   22503 SC_InteractState_All_Data_RSP          {"interact_states#1": [{"inst_id#2": 205001001001, "state#3": 20501, "type#1": 1}]}
   934.1s s2c   10314 SC_Task_Accept_Info_Rsp                {"task_accept_infos#2": [{"task_id#1": 80728, "task_type#2": 1}, {"task_id#1": 31046, "task_type#2": 1}, {"task_id#1": 31110, "task_type#2": 1}, {"task_id#1": 31081, "task_type#2": 1}, {"task_id#1": 3…
   934.1s s2c   23901 SC_Profile_Full_Data_Rsp               {"profile_data#2": {"achievement_low_count#17": 5, "character_unlock_count#13": 2, "decoration_id#8": 22240001, "gender#22": 2, "head_frame_id#6": 22220001, "head_icon_id#5": 22210001, "intel_center_l…
   934.2s c2s   20450 CS_Achievement_Query                   
   934.2s c2s   24460 CS_Npc_Pos_Req                         {"map_ids#1": ["a9dc98c4f402aadc98c4f402e1f398c4f402"]}
   934.2s c2s   10322 CS_Task_Track_Req                      {"task#1": {"task_id#1": 11002, "task_type#2": 1}, "world_map_id#2": 100}
   934.3s c2s   23802 CS_Battle_Verify_Switch_Query_Req      
   934.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286554, "end_frame#4": 112570, "events#5": [{"frame_id#1": 112318, "seq_in_frame#3": 2, "skill_cast#10": {"character_id#4": 1001, "inst_id#1": 73624064726741249, "skill_id#…
   934.3s s2c   20451 SC_Achievement_Query                   {"data#2": {"achievement_group_list#2": [{"achievement_group_id#1": 503}, {"achievement_group_id#1": 502}, {"achievement_group_id#1": 501}, {"achievement_group_id#1": 403}, {"achievement_group_id#1": …
   934.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286554, "end_frame#4": 112570, "events#5": [{"battle_end#16": {}, "frame_id#1": 112570, "seq_in_frame#3": 1, "ts_ms#2": 1797930539286}], "segment_id#2": 10, "start_frame#3"…
   934.4s s2c   24461 SC_Npc_Pos_Res                         {"npcs#2": [{"id#1": 44010003, "pos#2": {"x#1": 10980000, "y#2": 3280000, "z#3": 3313155}, "rot#3": {}}, {"id#1": 33020031, "pos#2": {"x#1": 14532928, "y#2": 1220794, "z#3": 3101664}, "rot#3": {"y#2":…
   934.4s s2c   10323 SC_Task_Track_Rsp                      {"task#2": {"task_id#1": 11002, "task_type#2": 1}, "world_map_id#3": 100}
   934.4s s2c   23803 SC_Battle_Verify_Switch_Query_Rsp      {"report_enabled#1": true}
   934.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286554, "segment_id#3": 9}
   934.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286554, "segment_id#3": 10}
   936.0s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1100200100, "progress#3": 1, "task_type#2": 1}
   936.0s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 90060100, "progress#3": 1, "task_type#2": 2}
   936.0s c2s   10600 CS_Buff_Sync                           
   936.3s s2c   10212 SC_Item_Bag_Change_Ntf                 {"items#2": [{"item_id#1": 11201003, "item_num#2": 11}, {"is_new#3": true, "item_id#1": 11401001, "item_num#2": 3}], "reason#1": 10}
   936.3s s2c   10217 SC_Award_Show_Ntf                      {"items#1": [{"item_count#2": 1, "item_id#1": 11201003}, {"is_new#3": true, "item_count#2": 3, "item_id#1": 11401001}], "source#3": 10, "type#2": 1}
   936.3s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1100200100, "progress#4": 1, "task_type#3": 1}
   936.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1100200200}, {"action_id#1": 1100200201}], "step_id#1": 11002002}, "is_activated#4": true, "task_id#1": 11002, "task_type#2": 1}}
   936.3s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 90060100, "progress#4": 1, "task_type#3": 2}
   936.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 2, "updated_data#1": {"task_id#1": 9006, "task_type#2": 2}}
   936.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 90000100}], "step_id#1": 900001}, "is_activated#4": true, "task_id#1": 9000, "task_type#2": 2}}
   936.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 90030100}], "step_id#1": 900301}, "is_activated#4": true, "task_id#1": 9003, "task_type#2": 2}}
   936.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 900610100}], "step_id#1": 9006101}, "is_activated#4": true, "task_id#1": 90061, "task_type#2": 2}}
   936.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 900620100}], "step_id#1": 9006201}, "is_activated#4": true, "task_id#1": 90062, "task_type#2": 2}}
   936.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 900630100}], "step_id#1": 9006301}, "is_activated#4": true, "task_id#1": 90063, "task_type#2": 2}}
   936.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 90300100}], "step_id#1": 903001}, "is_activated#4": true, "task_id#1": 9030, "task_type#2": 2}}
   936.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 112511250100}], "step_id#1": 1125112501}, "is_activated#4": true, "task_id#1": 11251125, "task_type#2": 2}}
   936.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111311130100}], "step_id#1": 1113111301}, "is_activated#4": true, "task_id#1": 11131113, "task_type#2": 2}}
   936.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114111410100}], "step_id#1": 1141114101}, "is_activated#4": true, "task_id#1": 11411141, "task_type#2": 2}}
   936.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 112411240100}], "step_id#1": 1124112401}, "is_activated#4": true, "task_id#1": 11241124, "task_type#2": 2}}
   936.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 112611260100}], "step_id#1": 1126112601}, "is_activated#4": true, "task_id#1": 11261126, "task_type#2": 2}}
   936.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111411140100}], "step_id#1": 1114111401}, "is_activated#4": true, "task_id#1": 11141114, "task_type#2": 2}}
   936.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 112211220100}], "step_id#1": 1122112201}, "is_activated#4": true, "task_id#1": 11221122, "task_type#2": 2}}
   936.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 112311230100}], "step_id#1": 1123112301}, "is_activated#4": true, "task_id#1": 11231123, "task_type#2": 2}}
   936.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 112212010000}], "step_id#1": 1122120100}, "is_activated#4": true, "task_id#1": 11221201, "task_type#2": 2}}
   936.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 61030010100}], "step_id#1": 610300101}, "is_activated#4": true, "task_id#1": 6103001, "task_type#2": 2}}
   936.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 61060010100}], "step_id#1": 610600101}, "is_activated#4": true, "task_id#1": 6106001, "task_type#2": 2}}
   936.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 61040010100}], "step_id#1": 610400101}, "is_activated#4": true, "task_id#1": 6104001, "task_type#2": 2}}
   936.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 61050010100}], "step_id#1": 610500101}, "is_activated#4": true, "task_id#1": 6105001, "task_type#2": 2}}
   936.3s s2c   10601 SC_Buff_Sync                           
   936.3s s2c   10744 SC_RedPoint_Update_Notify              {"notify_type#1": 1, "updated_dynamic_red_point_list#3": [{"bussiness_ids#2": ["a9eeb705"], "red_point_id#1": 3004}]}
   936.4s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1100200201, "progress#3": 1, "task_type#2": 1}
   936.5s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1100200201, "progress#4": 1, "task_type#3": 1}
   936.5s c2s   20000 CS_SavePoint_Unlock                    {"savepoint_id#1": 12020005}
   936.5s c2s   20000 CS_SavePoint_Unlock                    {"savepoint_id#1": 12020019}
   936.8s s2c   20001 SC_SavePoint_Unlock                    {"savepoint_id#2": 12020005}
   936.8s s2c   20001 SC_SavePoint_Unlock                    {"savepoint_id#2": 12020019}
   936.9s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 90000100, "progress#3": 1, "task_type#2": 2}
   936.9s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 90030100, "progress#3": 1, "task_type#2": 2}
   937.0s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 900620100, "progress#3": 1, "task_type#2": 2}
   937.0s c2s   20005 CS_SavePoint_Sync                      {"savepoint_id#1": 12020019}
   937.0s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 900630100, "progress#3": 1, "task_type#2": 2}
   937.1s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 90000100, "progress#4": 1, "task_type#3": 2}
   937.1s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 2, "updated_data#1": {"task_id#1": 9000, "task_type#2": 2}}
   937.1s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 90020100}], "step_id#1": 900201}, "is_activated#4": true, "task_id#1": 9002, "task_type#2": 2}}
   937.1s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 90300100, "progress#3": 1, "task_type#2": 2}
   937.2s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 90030100, "progress#4": 1, "task_type#3": 2}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 2, "updated_data#1": {"task_id#1": 9003, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 90050100}], "step_id#1": 900501}, "is_activated#4": true, "task_id#1": 9005, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 90170000}], "step_id#1": 901700}, "is_activated#4": true, "task_id#1": 9017, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111112010000}], "step_id#1": 1111120100}, "is_activated#4": true, "task_id#1": 11111201, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111112020000}], "step_id#1": 1111120200}, "is_activated#4": true, "task_id#1": 11111202, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111112030000}], "step_id#1": 1111120300}, "is_activated#4": true, "task_id#1": 11111203, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111110020000}], "step_id#1": 1111100200}, "is_activated#4": true, "task_id#1": 11111002, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111110030000}], "step_id#1": 1111100300}, "is_activated#4": true, "task_id#1": 11111003, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111110040000}], "step_id#1": 1111100400}, "is_activated#4": true, "task_id#1": 11111004, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111115010000}], "step_id#1": 1111150100}, "is_activated#4": true, "task_id#1": 11111501, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111118010000}], "step_id#1": 1111180100}, "is_activated#4": true, "task_id#1": 11111801, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111118020000}], "step_id#1": 1111180200}, "is_activated#4": true, "task_id#1": 11111802, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111118030000}], "step_id#1": 1111180300}, "is_activated#4": true, "task_id#1": 11111803, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111115020000}], "step_id#1": 1111150200}, "is_activated#4": true, "task_id#1": 11111502, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 90180000}], "step_id#1": 901800}, "is_activated#4": true, "task_id#1": 9018, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111145010101}], "step_id#1": 1111450101}, "is_activated#4": true, "task_id#1": 11114501, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111137010000}], "step_id#1": 1111370100}, "is_activated#4": true, "task_id#1": 11113701, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111111090000}], "step_id#1": 1111110900}, "is_activated#4": true, "task_id#1": 11111109, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114151040000}], "step_id#1": 1141510400}, "is_activated#4": true, "task_id#1": 11415104, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111104020000}], "step_id#1": 1111040200}, "is_activated#4": true, "task_id#1": 11110402, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111104030000}], "step_id#1": 1111040300}, "is_activated#4": true, "task_id#1": 11110403, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111104060000}], "step_id#1": 1111040600}, "is_activated#4": true, "task_id#1": 11110406, "task_type#2": 2}}
   937.2s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 900620100, "progress#4": 1, "task_type#3": 2}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 2, "updated_data#1": {"task_id#1": 90062, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111103040000}], "step_id#1": 1111030400}, "is_activated#4": true, "task_id#1": 11110304, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111106130000}], "step_id#1": 1111061300}, "is_activated#4": true, "task_id#1": 11110613, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 90090000}], "step_id#1": 900900}, "is_activated#4": true, "task_id#1": 9009, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 90200000}], "step_id#1": 902000}, "is_activated#4": true, "task_id#1": 9020, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 90210000}], "step_id#1": 902100}, "is_activated#4": true, "task_id#1": 9021, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111204040000}], "step_id#1": 1112040400}, "is_activated#4": true, "task_id#1": 11120404, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111204030000}], "step_id#1": 1112040300}, "is_activated#4": true, "task_id#1": 11120403, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111204020000}], "step_id#1": 1112040200}, "is_activated#4": true, "task_id#1": 11120402, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 90310000}], "step_id#1": 903100}, "is_activated#4": true, "task_id#1": 9031, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111218020000}], "step_id#1": 1112180200}, "is_activated#4": true, "task_id#1": 11121802, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111218030000}], "step_id#1": 1112180300}, "is_activated#4": true, "task_id#1": 11121803, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111218040000}], "step_id#1": 1112180400}, "is_activated#4": true, "task_id#1": 11121804, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111212010000}], "step_id#1": 1112120100}, "is_activated#4": true, "task_id#1": 11121201, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111212020000}], "step_id#1": 1112120200}, "is_activated#4": true, "task_id#1": 11121202, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111212030000}], "step_id#1": 1112120300}, "is_activated#4": true, "task_id#1": 11121203, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111212040000}], "step_id#1": 1112120400}, "is_activated#4": true, "task_id#1": 11121204, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111210010000}], "step_id#1": 1112100100}, "is_activated#4": true, "task_id#1": 11121001, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111208010000}], "step_id#1": 1112080100}, "is_activated#4": true, "task_id#1": 11120801, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111215010000}], "step_id#1": 1112150100}, "is_activated#4": true, "task_id#1": 11121501, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111212050000}], "step_id#1": 1112120500}, "is_activated#4": true, "task_id#1": 11121205, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111207020000}], "step_id#1": 1112070200}, "is_activated#4": true, "task_id#1": 11120702, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111245010101}], "step_id#1": 1112450101}, "is_activated#4": true, "task_id#1": 11124501, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111237010000}], "step_id#1": 1112370100}, "is_activated#4": true, "task_id#1": 11123701, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 88880000}], "step_id#1": 888800}, "is_activated#4": true, "task_id#1": 8888, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111250010000}], "step_id#1": 1112500100}, "is_activated#4": true, "task_id#1": 11125001, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114151030000}], "step_id#1": 1141510300}, "is_activated#4": true, "task_id#1": 11415103, "task_type#2": 2}}
   937.2s s2c   20006 SC_SavePoint_Sync                      {"savepoint_id#2": 12020019}
   937.2s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 900630100, "progress#4": 1, "task_type#3": 2}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 2, "updated_data#1": {"task_id#1": 90063, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 90110000}], "step_id#1": 901100}, "is_activated#4": true, "task_id#1": 9011, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 90120000}], "step_id#1": 901200}, "is_activated#4": true, "task_id#1": 9012, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 90130000}], "step_id#1": 901300}, "is_activated#4": true, "task_id#1": 9013, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 90140000}], "step_id#1": 901400}, "is_activated#4": true, "task_id#1": 9014, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 90150000}], "step_id#1": 901500}, "is_activated#4": true, "task_id#1": 9015, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114204010000}], "step_id#1": 1142040100}, "is_activated#4": true, "task_id#1": 11420401, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114204020000}], "step_id#1": 1142040200}, "is_activated#4": true, "task_id#1": 11420402, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114204030000}], "step_id#1": 1142040300}, "is_activated#4": true, "task_id#1": 11420403, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 90230000}], "step_id#1": 902300}, "is_activated#4": true, "task_id#1": 9023, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114213020000}], "step_id#1": 1142130200}, "is_activated#4": true, "task_id#1": 11421302, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114213030000}], "step_id#1": 1142130300}, "is_activated#4": true, "task_id#1": 11421303, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114212010000}], "step_id#1": 1142120100}, "is_activated#4": true, "task_id#1": 11421201, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114212020000}], "step_id#1": 1142120200}, "is_activated#4": true, "task_id#1": 11421202, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114212030000}], "step_id#1": 1142120300}, "is_activated#4": true, "task_id#1": 11421203, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114209010000}], "step_id#1": 1142090100}, "is_activated#4": true, "task_id#1": 11420901, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114202010000}], "step_id#1": 1142020100}, "is_activated#4": true, "task_id#1": 11420201, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114245020101}], "step_id#1": 1142450201}, "is_activated#4": true, "task_id#1": 11424502, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 90410000}], "step_id#1": 904100}, "is_activated#4": true, "task_id#1": 9041, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114245030101}], "step_id#1": 1142450301}, "is_activated#4": true, "task_id#1": 11424503, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114245010101}], "step_id#1": 1142450101}, "is_activated#4": true, "task_id#1": 11424501, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114237010000}], "step_id#1": 1142370100}, "is_activated#4": true, "task_id#1": 11423701, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114250000000}], "step_id#1": 1142500000}, "is_activated#4": true, "task_id#1": 11425000, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114250010000}], "step_id#1": 1142500100}, "is_activated#4": true, "task_id#1": 11425001, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114250020000}], "step_id#1": 1142500200}, "is_activated#4": true, "task_id#1": 11425002, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114250030000}], "step_id#1": 1142500300}, "is_activated#4": true, "task_id#1": 11425003, "task_type#2": 2}}
   937.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114251010000}], "step_id#1": 1142510100}, "is_activated#4": true, "task_id#1": 11425101, "task_type#2": 2}}
   937.3s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 90300100, "progress#4": 1, "task_type#3": 2}
   937.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 2, "updated_data#1": {"task_id#1": 9030, "task_type#2": 2}}
   937.4s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 114111410100, "progress#3": 1, "task_type#2": 2}
   937.5s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 114111410100, "progress#4": 1, "task_type#3": 2}
   937.5s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 2, "updated_data#1": {"task_id#1": 11411141, "task_type#2": 2}}
   937.5s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114104010000}], "step_id#1": 1141040100}, "is_activated#4": true, "task_id#1": 11410401, "task_type#2": 2}}
   937.5s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114104020000}], "step_id#1": 1141040200}, "is_activated#4": true, "task_id#1": 11410402, "task_type#2": 2}}
   937.5s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114104030000}], "step_id#1": 1141040300}, "is_activated#4": true, "task_id#1": 11410403, "task_type#2": 2}}
   937.5s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114104040000}], "step_id#1": 1141040400}, "is_activated#4": true, "task_id#1": 11410404, "task_type#2": 2}}
   937.5s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114110010000}], "step_id#1": 1141100100}, "is_activated#4": true, "task_id#1": 11411001, "task_type#2": 2}}
   937.5s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114110020000}], "step_id#1": 1141100200}, "is_activated#4": true, "task_id#1": 11411002, "task_type#2": 2}}
   937.5s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114110030000}], "step_id#1": 1141100300}, "is_activated#4": true, "task_id#1": 11411003, "task_type#2": 2}}
   937.5s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114113010000}], "step_id#1": 1141130100}, "is_activated#4": true, "task_id#1": 11411301, "task_type#2": 2}}
   937.5s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114113020000}], "step_id#1": 1141130200}, "is_activated#4": true, "task_id#1": 11411302, "task_type#2": 2}}
   937.5s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114113030000}], "step_id#1": 1141130300}, "is_activated#4": true, "task_id#1": 11411303, "task_type#2": 2}}
   937.5s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114113040000}], "step_id#1": 1141130400}, "is_activated#4": true, "task_id#1": 11411304, "task_type#2": 2}}
   937.5s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114104050000}], "step_id#1": 1141040500}, "is_activated#4": true, "task_id#1": 11410405, "task_type#2": 2}}
   937.5s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114112010000}], "step_id#1": 1141120100}, "is_activated#4": true, "task_id#1": 11411201, "task_type#2": 2}}
   937.5s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114112020000}], "step_id#1": 1141120200}, "is_activated#4": true, "task_id#1": 11411202, "task_type#2": 2}}
   937.5s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114112030000}], "step_id#1": 1141120300}, "is_activated#4": true, "task_id#1": 11411203, "task_type#2": 2}}
   937.5s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114115010000}], "step_id#1": 1141150100}, "is_activated#4": true, "task_id#1": 11411501, "task_type#2": 2}}
   937.5s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114111010000}], "step_id#1": 1141110100}, "is_activated#4": true, "task_id#1": 11411101, "task_type#2": 2}}
   937.5s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114109010000}], "step_id#1": 1141090100}, "is_activated#4": true, "task_id#1": 11410901, "task_type#2": 2}}
   937.5s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114102010000}], "step_id#1": 1141020100}, "is_activated#4": true, "task_id#1": 11410201, "task_type#2": 2}}
   937.5s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114145010101}], "step_id#1": 1141450101}, "is_activated#4": true, "task_id#1": 11414501, "task_type#2": 2}}
   937.5s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114145020101}], "step_id#1": 1141450201}, "is_activated#4": true, "task_id#1": 11414502, "task_type#2": 2}}
   937.5s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114129010000}], "step_id#1": 1141290100}, "is_activated#4": true, "task_id#1": 11412901, "task_type#2": 2}}
   937.5s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114145030101}], "step_id#1": 1141450301}, "is_activated#4": true, "task_id#1": 11414503, "task_type#2": 2}}
   937.5s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114145040101}], "step_id#1": 1141450401}, "is_activated#4": true, "task_id#1": 11414504, "task_type#2": 2}}
   937.5s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114137010000}], "step_id#1": 1141370100}, "is_activated#4": true, "task_id#1": 11413701, "task_type#2": 2}}
   937.5s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114150000000}], "step_id#1": 1141500000}, "is_activated#4": true, "task_id#1": 11415000, "task_type#2": 2}}
   937.5s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114150010000}], "step_id#1": 1141500100}, "is_activated#4": true, "task_id#1": 11415001, "task_type#2": 2}}
   937.5s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114150020000}], "step_id#1": 1141500200}, "is_activated#4": true, "task_id#1": 11415002, "task_type#2": 2}}
   937.5s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114151010000}], "step_id#1": 1141510100}, "is_activated#4": true, "task_id#1": 11415101, "task_type#2": 2}}
   938.4s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1100200200, "progress#3": 1, "task_type#2": 1}
   938.4s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1100200300, "progress#3": 1, "task_type#2": 1}
   938.5s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1100200200, "progress#4": 1, "task_type#3": 1}
   938.5s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1100200300}], "step_id#1": 11002003}, "is_activated#4": true, "task_id#1": 11002, "task_type#2": 1}}
   938.5s s2c   10912 SC_Unlock_Condition_Update_Ntf         {"unlock_condition_list#1": ["f6df8e318db1b90ec5eac38f01fdaaf734c9b6b90ef5bee3bf018dc3dfbf019de780900195eadfbf01858de4bf0195dbe4bf01859cdfbf01ed97e3bf019d82e5bf018dddebc601a5a9e5bf01e5f0e2bf01fdf4debf…
   938.5s s2c   10912 SC_Unlock_Condition_Update_Ntf         {"unlock_condition_list#1": ["f6df8e318db1b90ec5eac38f01fdaaf734c9b6b90ef5bee3bf018dc3dfbf019de780900195eadfbf01858de4bf0195dbe4bf01859cdfbf01ed97e3bf019d82e5bf018dddebc601a5a9e5bf01e5f0e2bf01fdf4debf…
   938.6s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1100200300, "progress#4": 1, "task_type#3": 1}
   938.6s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1100200400}], "step_id#1": 11002004}, "is_activated#4": true, "task_id#1": 11002, "task_type#2": 1}}
   938.6s s2c   10913 SC_Unlock_Feature_Update_Ntf           {"unlock_feature_list#1": [{"feature_id#1": 44}, {"feature_id#1": 43}, {"feature_id#1": 36}, {"feature_id#1": 35}, {"feature_id#1": 33}, {"feature_id#1": 31}, {"feature_id#1": 27}, {"feature_id#1": 22…
   938.6s s2c   10913 SC_Unlock_Feature_Update_Ntf           {"unlock_feature_list#1": [{"feature_id#1": 44}, {"feature_id#1": 43}, {"feature_id#1": 36}, {"feature_id#1": 35}, {"feature_id#1": 33}, {"feature_id#1": 31}, {"feature_id#1": 27}, {"feature_id#1": 22…
   938.6s s2c   10913 SC_Unlock_Feature_Update_Ntf           {"unlock_feature_list#1": [{"feature_id#1": 44}, {"feature_id#1": 43}, {"feature_id#1": 36}, {"feature_id#1": 35}, {"feature_id#1": 33}, {"feature_id#1": 31}, {"feature_id#1": 27}, {"feature_id#1": 22…
   938.6s s2c   10913 SC_Unlock_Feature_Update_Ntf           {"unlock_feature_list#1": [{"feature_id#1": 44}, {"feature_id#1": 43}, {"feature_id#1": 36}, {"feature_id#1": 35}, {"feature_id#1": 33}, {"feature_id#1": 31}, {"feature_id#1": 27}, {"feature_id#1": 22…
   938.6s s2c   10913 SC_Unlock_Feature_Update_Ntf           {"unlock_feature_list#1": [{"feature_id#1": 44}, {"feature_id#1": 43}, {"feature_id#1": 36}, {"feature_id#1": 35}, {"feature_id#1": 33}, {"feature_id#1": 31}, {"feature_id#1": 27}, {"feature_id#1": 22…
   938.6s s2c   10913 SC_Unlock_Feature_Update_Ntf           {"unlock_feature_list#1": [{"feature_id#1": 44}, {"feature_id#1": 43}, {"feature_id#1": 36}, {"feature_id#1": 35}, {"feature_id#1": 33}, {"feature_id#1": 31}, {"feature_id#1": 27}, {"feature_id#1": 22…
   938.6s s2c   10913 SC_Unlock_Feature_Update_Ntf           {"unlock_feature_list#1": [{"feature_id#1": 44}, {"feature_id#1": 43}, {"feature_id#1": 36}, {"feature_id#1": 35}, {"feature_id#1": 33}, {"feature_id#1": 31}, {"feature_id#1": 27}, {"feature_id#1": 22…
   938.6s s2c   10913 SC_Unlock_Feature_Update_Ntf           {"unlock_feature_list#1": [{"feature_id#1": 44}, {"feature_id#1": 43}, {"feature_id#1": 36}, {"feature_id#1": 35}, {"feature_id#1": 33}, {"feature_id#1": 31}, {"feature_id#1": 27}, {"feature_id#1": 22…
   938.6s s2c   10913 SC_Unlock_Feature_Update_Ntf           {"unlock_feature_list#1": [{"feature_id#1": 44}, {"feature_id#1": 43}, {"feature_id#1": 36}, {"feature_id#1": 35}, {"feature_id#1": 33}, {"feature_id#1": 31}, {"feature_id#1": 30}, {"feature_id#1": 27…
   941.4s s2c   10912 SC_Unlock_Condition_Update_Ntf         {"unlock_condition_list#1": ["eddcb90ef6df8e318db1b90ec5eac38f01fdaaf734c9b6b90ef5bee3bf018dc3dfbf019de780900195eadfbf01858de4bf0195dbe4bf01859cdfbf01ed97e3bf019d82e5bf018dddebc601a5a9e5bf01e5f0e2bf01…
   941.4s s2c   10912 SC_Unlock_Condition_Update_Ntf         {"unlock_condition_list#1": ["eddcb90ef6df8e318db1b90ec5eac38f01fdaaf734c9b6b90ef5bee3bf018dc3dfbf019de780900195eadfbf01858de4bf01ddd9b90e95dbe4bf01859cdfbf01ed97e3bf019d82e5bf018dddebc601a5a9e5bf01e5…
   941.9s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 61030010100, "progress#3": 1, "task_type#2": 2}
   942.1s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 61030010100, "progress#4": 1, "task_type#3": 2}
   942.1s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 2, "updated_data#1": {"task_id#1": 6103001, "task_type#2": 2}}
   942.1s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 612345010101}], "step_id#1": 6123450101}, "is_activated#4": true, "task_id#1": 61234501, "task_type#2": 2}}
   942.1s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 612346010101}], "step_id#1": 6123460101}, "is_activated#4": true, "task_id#1": 61234601, "task_type#2": 2}}
   942.1s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 612304010000}], "step_id#1": 6123040100}, "is_activated#4": true, "task_id#1": 61230401, "task_type#2": 2}}
   942.1s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 612304020000}], "step_id#1": 6123040200}, "is_activated#4": true, "task_id#1": 61230402, "task_type#2": 2}}
   942.1s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 612311010000}], "step_id#1": 6123110100}, "is_activated#4": true, "task_id#1": 61231101, "task_type#2": 2}}
   942.1s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 612311020000}], "step_id#1": 6123110200}, "is_activated#4": true, "task_id#1": 61231102, "task_type#2": 2}}
   942.1s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 611311010000}], "step_id#1": 6113110100}, "is_activated#4": true, "task_id#1": 61131101, "task_type#2": 2}}
   942.1s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 611311020000}], "step_id#1": 6113110200}, "is_activated#4": true, "task_id#1": 61131102, "task_type#2": 2}}
   942.1s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 611311030000}], "step_id#1": 6113110300}, "is_activated#4": true, "task_id#1": 61131103, "task_type#2": 2}}
   942.1s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 611346010101}], "step_id#1": 6113460101}, "is_activated#4": true, "task_id#1": 61134601, "task_type#2": 2}}
   942.1s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 611346020101}], "step_id#1": 6113460201}, "is_activated#4": true, "task_id#1": 61134602, "task_type#2": 2}}
   942.1s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 611345010101}], "step_id#1": 6113450101}, "is_activated#4": true, "task_id#1": 61134501, "task_type#2": 2}}
   942.1s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 611345020101}], "step_id#1": 6113450201}, "is_activated#4": true, "task_id#1": 61134502, "task_type#2": 2}}
   942.1s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 611345030101}], "step_id#1": 6113450301}, "is_activated#4": true, "task_id#1": 61134503, "task_type#2": 2}}
   942.1s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 611312010000}], "step_id#1": 6113120100}, "is_activated#4": true, "task_id#1": 61131201, "task_type#2": 2}}
   942.1s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 611304010000}], "step_id#1": 6113040100}, "is_activated#4": true, "task_id#1": 61130401, "task_type#2": 2}}
   942.1s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 612411010000}], "step_id#1": 6124110100}, "is_activated#4": true, "task_id#1": 61241101, "task_type#2": 2}}
   942.1s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 612411020000}], "step_id#1": 6124110200}, "is_activated#4": true, "task_id#1": 61241102, "task_type#2": 2}}
   942.1s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 612611010000}], "step_id#1": 6126110100}, "is_activated#4": true, "task_id#1": 61261101, "task_type#2": 2}}
   942.1s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 612611020000}], "step_id#1": 6126110200}, "is_activated#4": true, "task_id#1": 61261102, "task_type#2": 2}}
   942.1s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 610399000100}, {"action_id#1": 610399000101}, {"action_id#1": 610399000102}, {"action_id#1": 610399000103}, {"ac…
   942.1s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 612355010000}], "step_id#1": 6123550100}, "is_activated#4": true, "task_id#1": 61235501, "task_type#2": 2}}
   942.1s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 61060010100, "progress#3": 1, "task_type#2": 2}
   942.1s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 61040010100, "progress#3": 1, "task_type#2": 2}
   942.2s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 61060010100, "progress#4": 1, "task_type#3": 2}
   942.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 2, "updated_data#1": {"task_id#1": 6106001, "task_type#2": 2}}
   942.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111304050000}], "step_id#1": 1113040500}, "is_activated#4": true, "task_id#1": 11130405, "task_type#2": 2}}
   942.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111304080000}], "step_id#1": 1113040800}, "is_activated#4": true, "task_id#1": 11130408, "task_type#2": 2}}
   942.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 611311040000}], "step_id#1": 6113110400}, "is_activated#4": true, "task_id#1": 61131104, "task_type#2": 2}}
   942.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 611311050000}], "step_id#1": 6113110500}, "is_activated#4": true, "task_id#1": 61131105, "task_type#2": 2}}
   942.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 611311060000}], "step_id#1": 6113110600}, "is_activated#4": true, "task_id#1": 61131106, "task_type#2": 2}}
   942.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 611352010000}], "step_id#1": 6113520100}, "is_activated#4": true, "task_id#1": 61135201, "task_type#2": 2}}
   942.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111304040000}], "step_id#1": 1113040400}, "is_activated#4": true, "task_id#1": 11130404, "task_type#2": 2}}
   942.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111304090000}], "step_id#1": 1113040900}, "is_activated#4": true, "task_id#1": 11130409, "task_type#2": 2}}
   942.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111360010000}], "step_id#1": 1113600100}, "is_activated#4": true, "task_id#1": 11136001, "task_type#2": 2}}
   942.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111360020000}], "step_id#1": 1113600200}, "is_activated#4": true, "task_id#1": 11136002, "task_type#2": 2}}
   942.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111360030000}, {"action_id#1": 111360030010}], "step_id#1": 1113600300}, "is_activated#4": true, "task_id#1": 11…
   942.4s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 61040010100, "progress#4": 1, "task_type#3": 2}
   942.4s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 2, "updated_data#1": {"task_id#1": 6104001, "task_type#2": 2}}
   942.4s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114245040101}], "step_id#1": 1142450401}, "is_activated#4": true, "task_id#1": 11424504, "task_type#2": 2}}
   942.4s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114229010000}], "step_id#1": 1142290100}, "is_activated#4": true, "task_id#1": 11422901, "task_type#2": 2}}
   942.4s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114204500000}], "step_id#1": 1142045000}, "is_activated#4": true, "task_id#1": 11420450, "task_type#2": 2}}
   942.4s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114204510000}], "step_id#1": 1142045100}, "is_activated#4": true, "task_id#1": 11420451, "task_type#2": 2}}
   942.4s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114204520000}], "step_id#1": 1142045200}, "is_activated#4": true, "task_id#1": 11420452, "task_type#2": 2}}
   943.9s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 61050010100, "progress#3": 1, "task_type#2": 2}
   944.0s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 61050010100, "progress#4": 1, "task_type#3": 2}
   944.0s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 2, "updated_data#1": {"task_id#1": 6105001, "task_type#2": 2}}
   944.0s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 114103110000}], "step_id#1": 1141031100}, "is_activated#4": true, "task_id#1": 11410311, "task_type#2": 2}}
   944.0s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 252006010101}], "step_id#1": 2520060101}, "is_activated#4": true, "task_id#1": 25200601, "task_type#2": 2}}
   944.0s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 252006040101}], "step_id#1": 2520060401}, "is_activated#4": true, "task_id#1": 25200604, "task_type#2": 2}}
   951.6s s2c   10212 SC_Item_Bag_Change_Ntf                 {"items#2": [{"item_id#1": 11201003, "item_num#2": 10}], "reason#1": 4}
   951.6s s2c   10404 SC_Money_Update                        {"amount#3": 85840, "type#2": 1}
   951.6s s2c   20802 SC_Outside_Attrib_Ntf                  {"data#1": {"attrib_data#2": [{"attrib_type#1": 101, "total_base#2": 8798832}, {"attrib_type#1": 102, "total_base#2": 621884}, {"attrib_type#1": 103, "total_base#2": 607250}, {"attrib_type#1": 104, "t…
   951.6s s2c   20802 SC_Outside_Attrib_Ntf                  {"data#1": {"attrib_data#2": [{"attrib_type#1": 101, "total_base#2": 8798832}, {"attrib_type#1": 102, "total_base#2": 621884}, {"attrib_type#1": 103, "total_base#2": 607250}, {"attrib_type#1": 104, "t…
   962.0s s2c   10212 SC_Item_Bag_Change_Ntf                 {"items#2": [{"is_new#3": true, "item_id#1": 21100001, "item_num#2": 2}], "reason#1": 32}
   962.0s s2c   10217 SC_Award_Show_Ntf                      {"items#1": [{"is_new#3": true, "item_count#2": 2, "item_id#1": 21100001}], "source#3": 32, "type#2": 1}
   962.1s s2c   10744 SC_RedPoint_Update_Notify              {"notify_type#1": 2, "updated_dynamic_red_point_list#3": [{"bussiness_ids#2": ["e907"], "red_point_id#1": 19001}]}
   965.8s s2c   10212 SC_Item_Bag_Change_Ntf                 {"items#2": [{"is_new#3": true, "item_id#1": 21100002, "item_num#2": 1}], "reason#1": 32}
   965.8s s2c   10217 SC_Award_Show_Ntf                      {"items#1": [{"is_new#3": true, "item_count#2": 1, "item_id#1": 21100002}], "source#3": 32, "type#2": 1}
   966.0s s2c   10744 SC_RedPoint_Update_Notify              {"notify_type#1": 2, "updated_dynamic_red_point_list#3": [{"bussiness_ids#2": ["fb07"], "red_point_id#1": 19001}]}
   992.1s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1100200400, "progress#3": 1, "task_type#2": 1}
   992.3s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1100200400, "progress#4": 1, "task_type#3": 1}
   992.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1100200500}], "step_id#1": 11002005}, "is_activated#4": true, "task_id#1": 11002, "task_type#2": 1}}
   998.9s c2s   23930 CS_Player_Level_Reward_Data_Req        
   999.1s s2c   23931 SC_Player_Level_Reward_Data_Rsp        {"nodes#2": [{"level#1": 1, "state#3": 3}, {"level#1": 2, "state#3": 3}, {"level#1": 3, "state#3": 3}, {"level#1": 4, "state#3": 2}, {"level#1": 5, "state#3": 2}, {"level#1": 6, "state#3": 2}, {"level…
  1005.9s c2s   23932 CS_Player_Level_Reward_Claim_Req       
  1006.0s s2c   10404 SC_Money_Update                        {"amount#3": 87840, "type#2": 1}
  1006.0s s2c   10404 SC_Money_Update                        {"amount#3": 225, "type#2": 3}
  1006.0s s2c   10404 SC_Money_Update                        {"amount#3": 89840, "type#2": 1}
  1006.0s s2c   10212 SC_Item_Bag_Change_Ntf                 {"items#2": [{"is_new#3": true, "item_id#1": 14300002, "item_num#2": 3}, {"is_new#3": true, "item_id#1": 14300001, "item_num#2": 1}, {"item_id#1": 11201002, "item_num#2": 4}], "reason#1": 112}
  1006.0s s2c   10217 SC_Award_Show_Ntf                      {"items#1": [{"is_new#3": true, "item_count#2": 3, "item_id#1": 14300002}, {"item_count#2": 2000, "item_id#1": 1}, {"item_count#2": 100, "item_id#1": 770002}, {"is_new#3": true, "item_count#2": 1, "it…
  1006.0s s2c   10744 SC_RedPoint_Update_Notify              {"notify_type#1": 1, "updated_dynamic_red_point_list#3": [{"bussiness_ids#2": ["e1e6e806e2e6e806"], "red_point_id#1": 3004}]}
  1006.0s s2c   23933 SC_Player_Level_Reward_Claim_Rsp       {"claimed_levels#2": ["040506"]}
  1006.1s s2c   10744 SC_RedPoint_Update_Notify              {"notify_type#1": 2, "updated_dynamic_red_point_list#3": [{"bussiness_ids#2": ["040506"], "red_point_id#1": 28001}]}
  1012.0s c2s   20450 CS_Achievement_Query                   
  1012.2s s2c   20451 SC_Achievement_Query                   {"data#2": {"achievement_group_list#2": [{"achievement_group_id#1": 503}, {"achievement_group_id#1": 502}, {"achievement_group_id#1": 501}, {"achievement_group_id#1": 403}, {"achievement_group_id#1": …
  1014.8s c2s   20452 CS_Achievement_Claim_Reward            {"all_achievement_ids#1": ["f64e"]}
  1015.0s s2c   10404 SC_Money_Update                        {"amount#3": 230, "type#2": 3}
  1015.0s s2c   10217 SC_Award_Show_Ntf                      {"items#1": [{"item_count#2": 5, "item_id#1": 770002}], "source#3": 16, "type#2": 1}
  1015.0s s2c   20453 SC_Achievement_Claim_Reward            {"all_achievement_ids#2": ["f64e"]}
  1015.2s s2c   10744 SC_RedPoint_Update_Notify              {"notify_type#1": 2, "updated_static_red_point_list#2": ["d40f"]}
  1029.5s s2c   10404 SC_Money_Update                        {"amount#3": 330, "type#2": 3}
  1029.5s s2c   10404 SC_Money_Update                        {"amount#3": 169840, "type#2": 1}
  1029.5s s2c   10404 SC_Money_Update                        {"amount#3": 170840, "type#2": 1}
  1029.5s s2c   10212 SC_Item_Bag_Change_Ntf                 {"items#2": [{"is_new#3": true, "item_id#1": 21100005, "item_num#2": 10}, {"item_id#1": 21100002, "item_num#2": 21}, {"item_id#1": 21100002, "item_num#2": 21}, {"item_id#1": 21100001, "item_num#2": 22…
  1029.5s s2c   10217 SC_Award_Show_Ntf                      {"items#1": [{"is_new#3": true, "item_count#2": 10, "item_id#1": 21100005}, {"item_count#2": 10, "item_id#1": 21100002}, {"item_count#2": 100, "item_id#1": 770002}, {"item_count#2": 10, "item_id#1": 2…
  1029.5s s2c   20802 SC_Outside_Attrib_Ntf                  {"data#1": {"attrib_data#2": [{"attrib_type#1": 101, "total_base#2": 6912000}, {"attrib_type#1": 102, "total_base#2": 349000}, {"attrib_type#1": 103, "total_base#2": 354000}, {"attrib_type#1": 104, "t…
  1029.5s s2c   10912 SC_Unlock_Condition_Update_Ntf         {"unlock_condition_list#1": ["f580f834eddcb90ef6df8e318db1b90ec5eac38f01fdaaf734c9b6b90ef5bee3bf018dc3dfbf019de780900195eadfbf01858de4bf01ddd9b90e95dbe4bf01859cdfbf01ed97e3bf019d82e5bf018dddebc601a5a9…
  1029.6s s2c   10744 SC_RedPoint_Update_Notify              {"notify_type#1": 1, "updated_dynamic_red_point_list#3": [{"bussiness_ids#2": ["d3af12"], "red_point_id#1": 6005}, {"bussiness_ids#2": ["e1c4940a"], "red_point_id#1": 3004}, {"bussiness_ids#2": ["e2cb…
  1029.8s s2c   10744 SC_RedPoint_Update_Notify              {"notify_type#1": 2, "updated_static_red_point_list#2": ["d20f"]}
  1229.3s c2s   23902 CS_Profile_Query_Req                   {"uid_list#1": ["aaea82d00d"]}
  1229.5s s2c   23903 SC_Profile_Query_Rsp                   {"query_result_list#2": [{"profile_data#2": {"achievement_low_count#17": 5, "character_unlock_count#13": 3, "decoration_id#8": 22240001, "gender#22": 2, "head_frame_id#6": 22220001, "head_icon_id#5": …
  1249.3s c2s   23902 CS_Profile_Query_Req                   {"uid_list#1": ["aaea82d00d"]}
  1249.5s s2c   23903 SC_Profile_Query_Rsp                   {"query_result_list#2": [{"profile_data#2": {"achievement_low_count#17": 5, "character_unlock_count#13": 3, "decoration_id#8": 22240001, "display_character_list#10": [{"character_id#2": 1011, "inst_id…
  1272.8s c2s   20910 CS_Clear_Battle_Data_Req               {"battle_keys#2": ["06"]}
  1272.9s s2c   20911 SC_Clear_Battle_Data_Rsp               {"remaining_count#2": 4}
  1273.8s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 10010100, "progress#3": 1, "task_type#2": 2}
  1274.0s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 10010100, "progress#4": 1, "task_type#3": 2}
  1274.0s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 2, "updated_data#1": {"task_id#1": 1001, "task_type#2": 2}}
  1274.6s c2s   20005 CS_SavePoint_Sync                      {"savepoint_id#1": 12020005}
  1274.8s s2c   20006 SC_SavePoint_Sync                      {"savepoint_id#2": 12020005}
  1279.4s c2s   20000 CS_SavePoint_Unlock                    {"savepoint_id#1": 12020006}
  1279.5s s2c   20001 SC_SavePoint_Unlock                    {"savepoint_id#2": 12020006}
  1282.1s c2s   20000 CS_SavePoint_Unlock                    {"savepoint_id#1": 12020004}
  1282.2s s2c   20001 SC_SavePoint_Unlock                    {"savepoint_id#2": 12020004}
  1283.8s c2s   20910 CS_Clear_Battle_Data_Req               {"battle_keys#2": ["04"]}
  1284.0s s2c   20911 SC_Clear_Battle_Data_Rsp               {"remaining_count#2": 3}
  1290.3s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1100200500, "progress#3": 1, "task_type#2": 1}
  1290.4s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1100200500, "progress#4": 1, "task_type#3": 1}
  1290.4s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1100200600}], "step_id#1": 11002006}, "is_activated#4": true, "task_id#1": 11002, "task_type#2": 1}}
  1290.7s c2s   20005 CS_SavePoint_Sync                      {"savepoint_id#1": 12020004}
  1290.8s s2c   20006 SC_SavePoint_Sync                      {"savepoint_id#2": 12020004}
  1290.9s c2s   20910 CS_Clear_Battle_Data_Req               {"battle_keys#2": ["07"]}
  1291.0s s2c   20911 SC_Clear_Battle_Data_Rsp               {"remaining_count#2": 2}
  1292.3s c2s   20000 CS_SavePoint_Unlock                    {"savepoint_id#1": 12020009}
  1292.4s s2c   20001 SC_SavePoint_Unlock                    {"savepoint_id#2": 12020009}
  1295.2s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 112611260100, "progress#3": 1, "task_type#2": 2}
  1295.3s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 112611260100, "progress#4": 1, "task_type#3": 2}
  1295.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 2, "updated_data#1": {"task_id#1": 11261126, "task_type#2": 2}}
  1295.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 112610010000}], "step_id#1": 1126100100}, "is_activated#4": true, "task_id#1": 11261001, "task_type#2": 2}}
  1295.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 112610020000}], "step_id#1": 1126100200}, "is_activated#4": true, "task_id#1": 11261002, "task_type#2": 2}}
  1295.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 112610030000}], "step_id#1": 1126100300}, "is_activated#4": true, "task_id#1": 11261003, "task_type#2": 2}}
  1295.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 112610040000}], "step_id#1": 1126100400}, "is_activated#4": true, "task_id#1": 11261004, "task_type#2": 2}}
  1295.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 112610050000}], "step_id#1": 1126100500}, "is_activated#4": true, "task_id#1": 11261005, "task_type#2": 2}}
  1295.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 112629010000}], "step_id#1": 1126290100}, "is_activated#4": true, "task_id#1": 11262901, "task_type#2": 2}}
  1295.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 112604010000}], "step_id#1": 1126040100}, "is_activated#4": true, "task_id#1": 11260401, "task_type#2": 2}}
  1295.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 112604020000}], "step_id#1": 1126040200}, "is_activated#4": true, "task_id#1": 11260402, "task_type#2": 2}}
  1295.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 112612010000}], "step_id#1": 1126120100}, "is_activated#4": true, "task_id#1": 11261201, "task_type#2": 2}}
  1295.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 112612020000}], "step_id#1": 1126120200}, "is_activated#4": true, "task_id#1": 11261202, "task_type#2": 2}}
  1295.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 112612030000}], "step_id#1": 1126120300}, "is_activated#4": true, "task_id#1": 11261203, "task_type#2": 2}}
  1295.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 112612040000}], "step_id#1": 1126120400}, "is_activated#4": true, "task_id#1": 11261204, "task_type#2": 2}}
  1295.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 112612050000}], "step_id#1": 1126120500}, "is_activated#4": true, "task_id#1": 11261205, "task_type#2": 2}}
  1295.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 112612060000}], "step_id#1": 1126120600}, "is_activated#4": true, "task_id#1": 11261206, "task_type#2": 2}}
  1295.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 112615010000}], "step_id#1": 1126150100}, "is_activated#4": true, "task_id#1": 11261501, "task_type#2": 2}}
  1295.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 112615020000}], "step_id#1": 1126150200}, "is_activated#4": true, "task_id#1": 11261502, "task_type#2": 2}}
  1295.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 112602010000}], "step_id#1": 1126020100}, "is_activated#4": true, "task_id#1": 11260201, "task_type#2": 2}}
  1295.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 112609010000}], "step_id#1": 1126090100}, "is_activated#4": true, "task_id#1": 11260901, "task_type#2": 2}}
  1295.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 112646030101}], "step_id#1": 1126460301}, "is_activated#4": true, "task_id#1": 11264603, "task_type#2": 2}}
  1295.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 112646020101}], "step_id#1": 1126460201}, "is_activated#4": true, "task_id#1": 11264602, "task_type#2": 2}}
  1295.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 112646010101}], "step_id#1": 1126460101}, "is_activated#4": true, "task_id#1": 11264601, "task_type#2": 2}}
  1295.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 112645010101}], "step_id#1": 1126450101}, "is_activated#4": true, "task_id#1": 11264501, "task_type#2": 2}}
  1295.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 112645020101}], "step_id#1": 1126450201}, "is_activated#4": true, "task_id#1": 11264502, "task_type#2": 2}}
  1295.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 112645030101}], "step_id#1": 1126450301}, "is_activated#4": true, "task_id#1": 11264503, "task_type#2": 2}}
  1295.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 112645040101}], "step_id#1": 1126450401}, "is_activated#4": true, "task_id#1": 11264504, "task_type#2": 2}}
  1295.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 112637010000}], "step_id#1": 1126370100}, "is_activated#4": true, "task_id#1": 11263701, "task_type#2": 2}}
  1295.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 112650010000}], "step_id#1": 1126500100}, "is_activated#4": true, "task_id#1": 11265001, "task_type#2": 2}}
  1295.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 112650020000}], "step_id#1": 1126500200}, "is_activated#4": true, "task_id#1": 11265002, "task_type#2": 2}}
  1295.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 112650030000}], "step_id#1": 1126500300}, "is_activated#4": true, "task_id#1": 11265003, "task_type#2": 2}}
  1295.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 112650040000}], "step_id#1": 1126500400}, "is_activated#4": true, "task_id#1": 11265004, "task_type#2": 2}}
  1295.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 112650050000}], "step_id#1": 1126500500}, "is_activated#4": true, "task_id#1": 11265005, "task_type#2": 2}}
  1295.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 112650060000}], "step_id#1": 1126500600}, "is_activated#4": true, "task_id#1": 11265006, "task_type#2": 2}}
  1295.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 112650070000}], "step_id#1": 1126500700}, "is_activated#4": true, "task_id#1": 11265007, "task_type#2": 2}}
  1295.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 112650080000}], "step_id#1": 1126500800}, "is_activated#4": true, "task_id#1": 11265008, "task_type#2": 2}}
  1295.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 112650090000}], "step_id#1": 1126500900}, "is_activated#4": true, "task_id#1": 11265009, "task_type#2": 2}}
  1295.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 112650100000}], "step_id#1": 1126501000}, "is_activated#4": true, "task_id#1": 11265010, "task_type#2": 2}}
  1295.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 612351010000}], "step_id#1": 6123510100}, "is_activated#4": true, "task_id#1": 61235101, "task_type#2": 2}}
  1295.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 612351020000}], "step_id#1": 6123510200}, "is_activated#4": true, "task_id#1": 61235102, "task_type#2": 2}}
  1295.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 252003010101}], "step_id#1": 2520030101}, "is_activated#4": true, "task_id#1": 25200301, "task_type#2": 2}}
  1295.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 252003040101}], "step_id#1": 2520030401}, "is_activated#4": true, "task_id#1": 25200304, "task_type#2": 2}}
  1299.0s c2s   20910 CS_Clear_Battle_Data_Req               {"battle_keys#2": ["03"]}
  1299.1s s2c   20911 SC_Clear_Battle_Data_Rsp               {"remaining_count#2": 3}
  1302.2s s2c   10404 SC_Money_Update                        {"amount#3": 171340, "type#2": 1}
  1302.2s s2c   10217 SC_Award_Show_Ntf                      {"items#1": [{"item_count#2": 500, "item_id#1": 1}], "source#3": 12, "type#2": 1}
  1304.9s s2c   10404 SC_Money_Update                        {"amount#3": 172340, "type#2": 1}
  1304.9s s2c   10217 SC_Award_Show_Ntf                      {"items#1": [{"item_count#2": 1000, "item_id#1": 1}], "source#3": 12, "type#2": 1}
  1309.9s s2c   10212 SC_Item_Bag_Change_Ntf                 {"items#2": [{"is_new#3": true, "item_id#1": 41030001, "item_num#2": 1}], "reason#1": 12}
  1309.9s s2c   10217 SC_Award_Show_Ntf                      {"items#1": [{"is_new#3": true, "item_count#2": 1, "item_id#1": 41030001}], "source#3": 12, "type#2": 1}
  1310.1s s2c   10744 SC_RedPoint_Update_Notify              {"notify_type#1": 1, "updated_dynamic_red_point_list#3": [{"bussiness_ids#2": ["f1a2c813"], "red_point_id#1": 3004}]}
  1313.1s c2s   20910 CS_Clear_Battle_Data_Req               {"battle_keys#2": ["0a"]}
  1313.2s s2c   20911 SC_Clear_Battle_Data_Rsp               {"remaining_count#2": 3}
  1315.8s c2s   20000 CS_SavePoint_Unlock                    {"savepoint_id#1": 17020035}
  1316.0s s2c   20001 SC_SavePoint_Unlock                    {"savepoint_id#2": 17020035}
  1322.2s c2s   20000 CS_SavePoint_Unlock                    {"savepoint_id#1": 12020017}
  1322.4s s2c   20001 SC_SavePoint_Unlock                    {"savepoint_id#2": 12020017}
  1325.0s c2s   20000 CS_SavePoint_Unlock                    {"savepoint_id#1": 17020037}
  1325.1s s2c   20001 SC_SavePoint_Unlock                    {"savepoint_id#2": 17020037}
  1325.5s c2s   20005 CS_SavePoint_Sync                      {"savepoint_id#1": 12020017}
  1325.7s s2c   20006 SC_SavePoint_Sync                      {"savepoint_id#2": 12020017}
  1327.7s c2s   20005 CS_SavePoint_Sync                      {"savepoint_id#1": 12020006}
  1327.8s s2c   20006 SC_SavePoint_Sync                      {"savepoint_id#2": 12020006}
  1335.2s c2s   20005 CS_SavePoint_Sync                      {"savepoint_id#1": 12020017}
  1335.4s s2c   20006 SC_SavePoint_Sync                      {"savepoint_id#2": 12020017}
  1336.3s c2s   20910 CS_Clear_Battle_Data_Req               {"battle_keys#2": ["05"]}
  1336.4s s2c   20911 SC_Clear_Battle_Data_Rsp               {"remaining_count#2": 4}
  1344.8s c2s   20910 CS_Clear_Battle_Data_Req               {"battle_keys#2": ["08"]}
  1344.9s s2c   20911 SC_Clear_Battle_Data_Rsp               {"remaining_count#2": 3}
  1347.1s s2c   10404 SC_Money_Update                        {"amount#3": 335, "type#2": 3}
  1347.1s s2c   10404 SC_Money_Update                        {"amount#3": 173340, "type#2": 1}
  1347.1s s2c   10212 SC_Item_Bag_Change_Ntf                 {"items#2": [{"is_new#3": true, "item_id#1": 11201001, "item_num#2": 2}, {"is_new#3": true, "item_id#1": 12220001, "item_num#2": 2}], "reason#1": 12}
  1347.1s s2c   10217 SC_Award_Show_Ntf                      {"items#1": [{"item_count#2": 5, "item_id#1": 770002}, {"is_new#3": true, "item_count#2": 2, "item_id#1": 11201001}, {"is_new#3": true, "item_count#2": 2, "item_id#1": 12220001}, {"item_count#2": 1000…
  1347.3s s2c   10744 SC_RedPoint_Update_Notify              {"notify_type#1": 1, "updated_dynamic_red_point_list#3": [{"bussiness_ids#2": ["e9d3ab05e1ece905"], "red_point_id#1": 3004}]}
  1355.2s c2s   20000 CS_SavePoint_Unlock                    {"savepoint_id#1": 33020027}
  1355.4s s2c   20001 SC_SavePoint_Unlock                    {"savepoint_id#2": 33020027}
  1356.7s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 90170000, "progress#3": 1, "task_type#2": 2}
  1356.8s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 90170100, "progress#3": 1, "task_type#2": 2}
  1356.8s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 90170000, "progress#4": 1, "task_type#3": 2}
  1356.8s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 90170100}], "step_id#1": 901701}, "is_activated#4": true, "task_id#1": 9017, "task_type#2": 2}}
  1357.0s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 90170100, "progress#4": 1, "task_type#3": 2}
  1357.0s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 90170200}], "step_id#1": 901702}, "is_activated#4": true, "task_id#1": 9017, "task_type#2": 2}}
  1358.0s c2s   20005 CS_SavePoint_Sync                      {"savepoint_id#1": 33020027}
  1358.1s s2c   20006 SC_SavePoint_Sync                      {"savepoint_id#2": 33020027}
  1364.5s c2s   20910 CS_Clear_Battle_Data_Req               {"battle_keys#2": ["10"]}
  1364.6s s2c   20911 SC_Clear_Battle_Data_Rsp               {"remaining_count#2": 6}
  1368.2s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 90170250, "progress#3": 1, "task_type#2": 2}
  1368.4s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 90170250, "progress#4": 1, "task_type#3": 2}
  1368.4s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 3, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 90170000}], "step_id#1": 901700}, "is_activated#4": true, "task_id#1": 9017, "task_type#2": 2}}
  1369.6s c2s   20910 CS_Clear_Battle_Data_Req               {"battle_keys#2": ["0b"]}
  1369.7s s2c   20911 SC_Clear_Battle_Data_Rsp               {"remaining_count#2": 5}
  1372.2s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 90170000, "progress#3": 1, "task_type#2": 2}
  1372.3s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 90170100, "progress#3": 1, "task_type#2": 2}
  1372.4s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 90170000, "progress#4": 1, "task_type#3": 2}
  1372.4s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 90170100}], "step_id#1": 901701}, "is_activated#4": true, "task_id#1": 9017, "task_type#2": 2}}
  1372.5s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 90170100, "progress#4": 1, "task_type#3": 2}
  1372.5s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 90170200}], "step_id#1": 901702}, "is_activated#4": true, "task_id#1": 9017, "task_type#2": 2}}
  1373.8s c2s   10900 CS_Progress_Event_Trigger              {"event#1": 102}
  1374.0s s2c   10901 SC_Progress_Event_Trigger              
  1378.6s c2s   20900 CS_Enter_Battle                        {"battle_field_id#2": 100100102, "battle_play_id#6": 100100102, "battle_type#1": 1}
  1378.8s s2c   20901 SC_Enter_Battle                        {"battle_field_id#4": 100100102, "battle_type#3": 1, "battle_uid#2": 73624064726286809, "random_seed#5": 1642844523}
  1378.8s c2s   20906 CS_Start_Battle                        {"battle_field_id#3": 100100102, "battle_type#2": 1, "battle_uid#1": 73624064726286809}
  1378.9s s2c   20907 SC_Start_Battle                        {"battle_field_id#4": 100100102, "battle_type#3": 1, "battle_uid#2": 73624064726286809}
  1382.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286809, "end_frame#4": 149405, "segment_id#2": 1, "start_frame#3": 149126, "state#6": {"characters#4": [{"attrib_data#2": [{"attrib_type#1": 1, "value#2": 8798832}, {"attri…
  1382.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286809, "segment_id#3": 1}
  1387.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286809, "end_frame#4": 149787, "events#5": [{"add_affix#12": {"affix_atom_ids#3": ["e7df02"], "affix_id#2": 4503, "character_id#4": 1006, "inst_id#1": 73624064726742916}, "…
  1387.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286809, "segment_id#3": 2}
  1392.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286809, "end_frame#4": 150193, "events#5": [{"attack_hit#15": {"attack_info_id#3": 1605, "attack_source_id#8": 10012002, "attack_source_type#7": 1, "attack_uid#2": 10, "cha…
  1392.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286809, "segment_id#3": 3}
  1397.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286809, "end_frame#4": 150595, "events#5": [{"attack_hit#15": {"attack_info_id#3": 4564, "attack_source_id#8": 4564, "attack_source_name#9": "<redacted>", "attack_source_ty…
  1397.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286809, "segment_id#3": 4}
  1402.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286809, "end_frame#4": 151000, "events#5": [{"frame_id#1": 150619, "seq_in_frame#3": 3, "skill_cast#10": {"character_id#4": 1006, "inst_id#1": 73624064726742916, "skill_id#…
  1402.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286809, "segment_id#3": 5}
  1407.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286809, "end_frame#4": 151393, "events#5": [{"attack_hit#15": {"attack_info_id#3": 4566, "attack_source_id#8": 1006, "attack_source_type#7": 8, "attack_uid#2": 54, "charact…
  1407.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286809, "segment_id#3": 6}
  1412.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286809, "end_frame#4": 151792, "events#5": [{"attack_hit#15": {"attack_info_id#3": 1435, "attack_source_id#8": 10062004, "attack_source_type#7": 1, "attack_uid#2": 70, "cha…
  1412.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286809, "segment_id#3": 7}
  1417.4s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286809, "end_frame#4": 152201, "events#5": [{"frame_id#1": 151846, "seq_in_frame#3": 1, "skill_cast#10": {"character_id#4": 1001, "inst_id#1": 73624064726741249, "skill_id#…
  1417.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286809, "segment_id#3": 8}
  1417.5s s2c   20454 SC_Achievement_Complete_Notify         {"achievement_id#1": 40110, "finish_time#3": 1797931038956, "progress#2": 100000}
  1417.5s s2c   10744 SC_RedPoint_Update_Notify              {"notify_type#1": 1, "updated_static_red_point_list#2": ["d40f"]}
  1422.4s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286809, "end_frame#4": 152732, "events#5": [{"frame_id#1": 152203, "seq_in_frame#3": 3, "skill_cast#10": {"character_id#4": 1001, "inst_id#1": 73624064726741249, "skill_id#…
  1422.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286809, "segment_id#3": 9}
  1425.2s c2s   20902 CS_Leave_Battle                        {"anti_cheat_data#17": [{"hash#2": "880aaa732381d081517337305366149ff90fa4d915644279f13fc6af85163bcbef5f2c2253b9d258e87fc779c1091d67540a5c8d6fd9cb691eb5bc35ea53bf034a0f56d31fca00b19a62d8d7a3aae53a", "…
  1425.4s s2c   20802 SC_Outside_Attrib_Ntf                  {"data#1": {"attrib_data#2": [{"attrib_type#1": 101, "total_base#2": 8798832}, {"attrib_type#1": 102, "total_base#2": 621884}, {"attrib_type#1": 103, "total_base#2": 607250}, {"attrib_type#1": 104, "t…
  1425.4s s2c   20802 SC_Outside_Attrib_Ntf                  {"data#1": {"attrib_data#2": [{"attrib_type#1": 101, "total_base#2": 6912000}, {"attrib_type#1": 102, "total_base#2": 349000}, {"attrib_type#1": 103, "total_base#2": 354000}, {"attrib_type#1": 104, "t…
  1425.4s s2c   20903 SC_Leave_Battle                        {"battle_field_id#4": 100100102, "battle_result#5": 1, "battle_type#3": 1, "battle_uid#2": 73624064726286809}
  1427.4s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286809, "end_frame#4": 153134, "events#5": [{"frame_id#1": 152775, "seq_in_frame#3": 1, "summon_spawn#17": {"character_id#2": 1001, "inst_id#1": 73624064726741249, "skill_i…
  1427.4s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 73624064726286809, "end_frame#4": 153141, "events#5": [{"battle_end#16": {}, "frame_id#1": 153141, "seq_in_frame#3": 1, "ts_ms#2": 1797931048891}], "segment_id#2": 11, "start_frame#3"…
  1427.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286809, "segment_id#3": 10}
  1427.6s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 73624064726286809, "segment_id#3": 11}
  1433.2s s2c   10404 SC_Money_Update                        {"amount#3": 10000, "type#2": 17}
  1433.2s s2c   10217 SC_Award_Show_Ntf                      {"items#1": [{"is_new#3": true, "item_count#2": 10000, "item_id#1": 21100008}], "source#3": 109, "type#2": 1}
  1433.2s s2c   20802 SC_Outside_Attrib_Ntf                  {"data#1": {"attrib_data#2": [{"attrib_type#1": 101, "total_base#2": 8798832}, {"attrib_type#1": 102, "total_base#2": 621884}, {"attrib_type#1": 103, "total_base#2": 607250}, {"attrib_type#1": 104, "t…
  1434.2s c2s   20910 CS_Clear_Battle_Data_Req               {"battle_keys#2": ["12"]}
  1434.3s s2c   20911 SC_Clear_Battle_Data_Rsp               {"remaining_count#2": 6}
  1462.5s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 90170250, "progress#3": 1, "task_type#2": 2}
  1462.6s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 90170250, "progress#4": 1, "task_type#3": 2}
  1462.6s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 3, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 90170000}], "step_id#1": 901700}, "is_activated#4": true, "task_id#1": 9017, "task_type#2": 2}}
  1463.7s c2s   20910 CS_Clear_Battle_Data_Req               {"battle_keys#2": ["11"]}
  1464.0s s2c   20911 SC_Clear_Battle_Data_Rsp               {"remaining_count#2": 5}
  1466.7s c2s   20910 CS_Clear_Battle_Data_Req               {"battle_keys#2": ["0c"]}
  1466.9s s2c   20911 SC_Clear_Battle_Data_Rsp               {"remaining_count#2": 5}
  1469.4s c2s   20910 CS_Clear_Battle_Data_Req               {"battle_keys#2": ["0e"]}
  1469.5s s2c   20911 SC_Clear_Battle_Data_Rsp               {"remaining_count#2": 5}
  1470.9s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 90050100, "progress#3": 1, "task_type#2": 2}
  1471.0s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 900510300, "progress#3": 1, "task_type#2": 2}
  1471.1s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 90050100, "progress#4": 1, "task_type#3": 2}
  1471.1s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 900510300}], "step_id#1": 9005103}, "is_activated#4": true, "task_id#1": 9005, "task_type#2": 2}}
  1471.2s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 900510300, "progress#4": 1, "task_type#3": 2}
  1471.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 90050200}], "step_id#1": 900502}, "is_activated#4": true, "task_id#1": 9005, "task_type#2": 2}}
  1471.7s c2s   20000 CS_SavePoint_Unlock                    {"savepoint_id#1": 12020015}
  1471.7s c2s   20005 CS_SavePoint_Sync                      {"savepoint_id#1": 12020015}
  1471.9s s2c   20001 SC_SavePoint_Unlock                    {"savepoint_id#2": 12020015}
  1472.0s s2c   20006 SC_SavePoint_Sync                      {"savepoint_id#2": 12020015}
  1473.3s c2s   20000 CS_SavePoint_Unlock                    {"savepoint_id#1": 12020008}
  1473.5s s2c   20001 SC_SavePoint_Unlock                    {"savepoint_id#2": 12020008}
  1473.8s c2s   20000 CS_SavePoint_Unlock                    {"savepoint_id#1": 12020014}
  1474.0s s2c   20001 SC_SavePoint_Unlock                    {"savepoint_id#2": 12020014}
  1474.4s c2s   20005 CS_SavePoint_Sync                      {"savepoint_id#1": 12020008}
  1474.5s s2c   20006 SC_SavePoint_Sync                      {"savepoint_id#2": 12020008}
  1476.0s c2s   20005 CS_SavePoint_Sync                      {"savepoint_id#1": 12020014}
  1476.0s c2s   10900 CS_Progress_Event_Trigger              {"args#2": ["39303035"], "event#1": 101}
  1476.1s s2c   20006 SC_SavePoint_Sync                      {"savepoint_id#2": 12020014}
  1476.3s s2c   10901 SC_Progress_Event_Trigger              {"args#3": ["39303035"]}
  1478.7s s2c   10404 SC_Money_Update                        {"amount#3": 173840, "type#2": 1}
  1478.7s s2c   10217 SC_Award_Show_Ntf                      {"items#1": [{"item_count#2": 500, "item_id#1": 1}], "source#3": 12, "type#2": 1}
  1479.7s s2c   10404 SC_Money_Update                        {"amount#3": 174340, "type#2": 1}
  1479.7s s2c   10217 SC_Award_Show_Ntf                      {"items#1": [{"item_count#2": 500, "item_id#1": 1}], "source#3": 12, "type#2": 1}
  1479.8s c2s   20005 CS_SavePoint_Sync                      {"savepoint_id#1": 12020008}
  1479.9s s2c   20006 SC_SavePoint_Sync                      {"savepoint_id#2": 12020008}
  1480.8s c2s   20910 CS_Clear_Battle_Data_Req               {"battle_keys#2": ["13"]}
  1480.9s s2c   20911 SC_Clear_Battle_Data_Rsp               {"remaining_count#2": 4}
  1481.4s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 111311130100, "progress#3": 1, "task_type#2": 2}
  1481.4s c2s   20005 CS_SavePoint_Sync                      {"savepoint_id#1": 12020014}
  1481.6s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 111311130100, "progress#4": 1, "task_type#3": 2}
  1481.6s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 2, "updated_data#1": {"task_id#1": 11131113, "task_type#2": 2}}
  1481.6s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 90280000}], "step_id#1": 902800}, "is_activated#4": true, "task_id#1": 9028, "task_type#2": 2}}
  1481.6s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111315020000}], "step_id#1": 1113150200}, "is_activated#4": true, "task_id#1": 11131502, "task_type#2": 2}}
  1481.6s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111304030000}], "step_id#1": 1113040300}, "is_activated#4": true, "task_id#1": 11130403, "task_type#2": 2}}
  1481.6s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111310010000}], "step_id#1": 1113100100}, "is_activated#4": true, "task_id#1": 11131001, "task_type#2": 2}}
  1481.6s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111310020000}], "step_id#1": 1113100200}, "is_activated#4": true, "task_id#1": 11131002, "task_type#2": 2}}
  1481.6s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111310030000}], "step_id#1": 1113100300}, "is_activated#4": true, "task_id#1": 11131003, "task_type#2": 2}}
  1481.6s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111312010000}], "step_id#1": 1113120100}, "is_activated#4": true, "task_id#1": 11131201, "task_type#2": 2}}
  1481.6s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111318010000}], "step_id#1": 1113180100}, "is_activated#4": true, "task_id#1": 11131801, "task_type#2": 2}}
  1481.6s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111318020000}], "step_id#1": 1113180200}, "is_activated#4": true, "task_id#1": 11131802, "task_type#2": 2}}
  1481.6s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111318030000}], "step_id#1": 1113180300}, "is_activated#4": true, "task_id#1": 11131803, "task_type#2": 2}}
  1481.6s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111309010000}], "step_id#1": 1113090100}, "is_activated#4": true, "task_id#1": 11130901, "task_type#2": 2}}
  1481.6s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111345010101}], "step_id#1": 1113450101}, "is_activated#4": true, "task_id#1": 11134501, "task_type#2": 2}}
  1481.6s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111345020101}], "step_id#1": 1113450201}, "is_activated#4": true, "task_id#1": 11134502, "task_type#2": 2}}
  1481.6s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111318040000}], "step_id#1": 1113180400}, "is_activated#4": true, "task_id#1": 11131804, "task_type#2": 2}}
  1481.6s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111312020000}], "step_id#1": 1113120200}, "is_activated#4": true, "task_id#1": 11131202, "task_type#2": 2}}
  1481.6s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111337010000}], "step_id#1": 1113370100}, "is_activated#4": true, "task_id#1": 11133701, "task_type#2": 2}}
  1481.6s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111350010000}], "step_id#1": 1113500100}, "is_activated#4": true, "task_id#1": 11135001, "task_type#2": 2}}
  1481.6s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111350020000}], "step_id#1": 1113500200}, "is_activated#4": true, "task_id#1": 11135002, "task_type#2": 2}}
  1481.6s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111311080000}], "step_id#1": 1113110800}, "is_activated#4": true, "task_id#1": 11131108, "task_type#2": 2}}
  1481.6s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 252004010101}], "step_id#1": 2520040101}, "is_activated#4": true, "task_id#1": 25200401, "task_type#2": 2}}
  1481.6s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 252004040101}], "step_id#1": 2520040401}, "is_activated#4": true, "task_id#1": 25200404, "task_type#2": 2}}
  1481.6s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111304010000}], "step_id#1": 1113040100}, "is_activated#4": true, "task_id#1": 11130401, "task_type#2": 2}}
  1481.6s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111304020000}], "step_id#1": 1113040200}, "is_activated#4": true, "task_id#1": 11130402, "task_type#2": 2}}
  1481.6s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111303020000}], "step_id#1": 1113030200}, "is_activated#4": true, "task_id#1": 11130302, "task_type#2": 2}}
  1481.6s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111307030000}], "step_id#1": 1113070300}, "is_activated#4": true, "task_id#1": 11130703, "task_type#2": 2}}
  1481.7s s2c   20006 SC_SavePoint_Sync                      {"savepoint_id#2": 12020014}
  1481.8s c2s   20910 CS_Clear_Battle_Data_Req               {"battle_keys#2": ["0f"]}
  1481.9s s2c   20911 SC_Clear_Battle_Data_Rsp               {"remaining_count#2": 3}
  1491.7s c2s   20005 CS_SavePoint_Sync                      {"savepoint_id#1": 12020008}
  1491.8s s2c   20006 SC_SavePoint_Sync                      {"savepoint_id#2": 12020008}
  1493.0s c2s   20910 CS_Clear_Battle_Data_Req               {"battle_keys#2": ["14"]}
  1493.1s s2c   20911 SC_Clear_Battle_Data_Rsp               {"remaining_count#2": 3}
  1494.3s c2s   20910 CS_Clear_Battle_Data_Req               {"battle_keys#2": ["0d"]}
  1494.4s s2c   20911 SC_Clear_Battle_Data_Rsp               {"remaining_count#2": 2}
  1504.6s s2c   10404 SC_Money_Update                        {"amount#3": 340, "type#2": 3}
  1504.6s s2c   10404 SC_Money_Update                        {"amount#3": 175340, "type#2": 1}
  1504.6s s2c   10212 SC_Item_Bag_Change_Ntf                 {"items#2": [{"item_id#1": 11201001, "item_num#2": 4}, {"item_id#1": 12220001, "item_num#2": 4}], "reason#1": 12}
  1504.6s s2c   10217 SC_Award_Show_Ntf                      {"items#1": [{"item_count#2": 5, "item_id#1": 770002}, {"item_count#2": 2, "item_id#1": 11201001}, {"item_count#2": 2, "item_id#1": 12220001}, {"item_count#2": 1000, "item_id#1": 1}, {"item_count#2": …
  1507.3s c2s   20000 CS_SavePoint_Unlock                    {"savepoint_id#1": 17020034}
  1507.5s s2c   20001 SC_SavePoint_Unlock                    {"savepoint_id#2": 17020034}
  1507.9s c2s   20005 CS_SavePoint_Sync                      {"savepoint_id#1": 17020037}
  1508.1s s2c   20006 SC_SavePoint_Sync                      {"savepoint_id#2": 17020037}
  1510.1s c2s   20000 CS_SavePoint_Unlock                    {"savepoint_id#1": 12020013}
  1510.2s s2c   20001 SC_SavePoint_Unlock                    {"savepoint_id#2": 12020013}
  1513.3s c2s   20000 CS_SavePoint_Unlock                    {"savepoint_id#1": 12020011}
  1513.3s c2s   20005 CS_SavePoint_Sync                      {"savepoint_id#1": 17020034}
  1513.4s s2c   20001 SC_SavePoint_Unlock                    {"savepoint_id#2": 12020011}
  1513.6s s2c   20006 SC_SavePoint_Sync                      {"savepoint_id#2": 17020034}
  1538.8s c2s   20910 CS_Clear_Battle_Data_Req               {"battle_keys#2": ["19"]}
  1538.9s s2c   20911 SC_Clear_Battle_Data_Rsp               {"remaining_count#2": 5}
  1549.7s s2c   10217 SC_Award_Show_Ntf                      {"items#1": [{"is_new#3": true, "item_count#2": 1, "item_id#1": 21700008}], "source#3": 12, "type#2": 1}
  1549.8s s2c   10744 SC_RedPoint_Update_Notify              {"notify_type#1": 1, "updated_dynamic_red_point_list#3": [{"bussiness_ids#2": ["e2a03e"], "red_point_id#1": 26000}]}
  1552.4s c2s   20000 CS_SavePoint_Unlock                    {"savepoint_id#1": 17020018}
  1552.5s s2c   20001 SC_SavePoint_Unlock                    {"savepoint_id#2": 17020018}
  1556.3s s2c   10212 SC_Item_Bag_Change_Ntf                 {"items#2": [{"is_new#3": true, "item_id#1": 41300037, "item_num#2": 1}], "reason#1": 12}
  1556.3s s2c   10217 SC_Award_Show_Ntf                      {"items#1": [{"is_new#3": true, "item_count#2": 1, "item_id#1": 41300037}], "source#3": 12, "type#2": 1}
  1556.4s s2c   10744 SC_RedPoint_Update_Notify              {"notify_type#1": 1, "updated_dynamic_red_point_list#3": [{"bussiness_ids#2": ["c5e0d813"], "red_point_id#1": 3004}]}
  1562.6s c2s   20005 CS_SavePoint_Sync                      {"savepoint_id#1": 12020011}
  1562.8s s2c   20006 SC_SavePoint_Sync                      {"savepoint_id#2": 12020011}
  1563.3s c2s   24460 CS_Npc_Pos_Req                         {"map_ids#1": ["91e498c4f402"]}
  1563.4s s2c   24461 SC_Npc_Pos_Res                         {"npcs#2": [{"id#1": 80601005, "pos#2": {"x#1": 12221425, "y#2": 6752172, "z#3": 3224100}, "rot#3": {}}, {"id#1": 13020006, "pos#2": {"x#1": 12756233, "y#2": 8712961, "z#3": 3342427}, "rot#3": {"y#2":…
  1564.5s c2s   20910 CS_Clear_Battle_Data_Req               {"battle_keys#2": ["1c"]}
  1564.6s s2c   20911 SC_Clear_Battle_Data_Rsp               {"remaining_count#2": 7}
  1566.2s c2s   20910 CS_Clear_Battle_Data_Req               {"battle_keys#2": ["1b"]}
  1566.4s s2c   20911 SC_Clear_Battle_Data_Rsp               {"remaining_count#2": 6}
  1569.9s s2c   10217 SC_Award_Show_Ntf                      {"items#1": [{"is_new#3": true, "item_count#2": 1, "item_id#1": 21700009}], "source#3": 12, "type#2": 1}
  1569.9s s2c   10744 SC_RedPoint_Update_Notify              {"notify_type#1": 1, "updated_dynamic_red_point_list#3": [{"bussiness_ids#2": ["e3a03e"], "red_point_id#1": 26000}]}
  1577.1s c2s   20005 CS_SavePoint_Sync                      {"savepoint_id#1": 17020034}
  1577.2s s2c   20006 SC_SavePoint_Sync                      {"savepoint_id#2": 17020034}
  1579.1s c2s   20910 CS_Clear_Battle_Data_Req               {"battle_keys#2": ["17"]}
  1579.3s s2c   20911 SC_Clear_Battle_Data_Rsp               {"remaining_count#2": 8}
  1580.4s c2s   20005 CS_SavePoint_Sync                      {"savepoint_id#1": 17020018}
  1580.5s s2c   20006 SC_SavePoint_Sync                      {"savepoint_id#2": 17020018}
  1583.1s c2s   20005 CS_SavePoint_Sync                      {"savepoint_id#1": 17020034}
  1583.3s s2c   20006 SC_SavePoint_Sync                      {"savepoint_id#2": 17020034}
  1593.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 1, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 3100400100}], "step_id#1": 31004001}, "is_activated#4": true, "task_id#1": 31004, "task_type#2": 1}}
  1593.4s s2c   10744 SC_RedPoint_Update_Notify              {"notify_type#1": 1, "updated_dynamic_red_point_list#3": [{"bussiness_ids#2": ["9cf201"], "red_point_id#1": 7001}]}
  1593.4s c2s   20005 CS_SavePoint_Sync                      {"savepoint_id#1": 17020018}
  1593.6s s2c   20006 SC_SavePoint_Sync                      {"savepoint_id#2": 17020018}
  1593.8s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 3100400100, "progress#3": 1, "task_type#2": 1}
  1594.0s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 3100400100, "progress#4": 1, "task_type#3": 1}
  1594.0s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 3100400200}], "step_id#1": 31004002}, "is_activated#4": true, "task_id#1": 31004, "task_type#2": 1}}
  1594.0s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 3100400200, "progress#3": 1, "task_type#2": 1}
  1594.1s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 3100402700, "progress#3": 1, "task_type#2": 1}
  1594.1s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 3100400200, "progress#4": 1, "task_type#3": 1}
  1594.1s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 3100402700}], "step_id#1": 31004027}, "is_activated#4": true, "task_id#1": 31004, "task_type#2": 1}}
  1594.2s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 3100402700, "progress#4": 1, "task_type#3": 1}
  1594.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 3100400300}], "step_id#1": 31004003}, "is_activated#4": true, "task_id#1": 31004, "task_type#2": 1}}
  1596.7s c2s   20000 CS_SavePoint_Unlock                    {"savepoint_id#1": 17020017}
  1596.9s s2c   20001 SC_SavePoint_Unlock                    {"savepoint_id#2": 17020017}
  1600.5s c2s   10900 CS_Progress_Event_Trigger              {"args#2": ["3131313231323031"], "event#1": 101}
  1600.5s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 111212010000, "progress#3": 1, "task_type#2": 2}
  1600.7s s2c   10901 SC_Progress_Event_Trigger              {"args#3": ["3131313231323031"]}
  1600.7s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 111212010100, "progress#3": 1, "task_type#2": 2}
  1600.8s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 111212010000, "progress#4": 1, "task_type#3": 2}
  1600.8s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111212010100}], "step_id#1": 1112120101}, "is_activated#4": true, "task_id#1": 11121201, "task_type#2": 2}}
  1600.8s s2c   10912 SC_Unlock_Condition_Update_Ntf         {"unlock_condition_list#1": ["99c6b90ef580f834eddcb90ef6df8e318db1b90ec5eac38f01fdaaf734c9b6b90ef5bee3bf018dc3dfbf019de780900195eadfbf01858de4bf01ddd9b90e95dbe4bf01859cdfbf01ed97e3bf019d82e5bf018dddeb…
  1600.9s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 111212010100, "progress#4": 1, "task_type#3": 2}
  1600.9s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111212010200}], "step_id#1": 1112120102}, "is_activated#4": true, "task_id#1": 11121201, "task_type#2": 2}}
  1603.0s s2c   10404 SC_Money_Update                        {"amount#3": 341, "type#2": 3}
  1603.0s s2c   10217 SC_Award_Show_Ntf                      {"items#1": [{"item_count#2": 1, "item_id#1": 770002}], "source#3": 34, "type#2": 1}
  1613.5s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 111212010200, "progress#3": 1, "task_type#2": 2}
  1613.7s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 111212010200, "progress#4": 1, "task_type#3": 2}
  1613.7s s2c   10404 SC_Money_Update                        {"amount#3": 351, "type#2": 3}
  1613.7s s2c   10404 SC_Money_Update                        {"amount#3": 177340, "type#2": 1}
  1613.7s s2c   10212 SC_Item_Bag_Change_Ntf                 {"items#2": [{"item_id#1": 11201002, "item_num#2": 6}, {"item_id#1": 12230001, "item_num#2": 4}], "reason#1": 104}
  1613.7s s2c   10217 SC_Award_Show_Ntf                      {"items#1": [{"item_count#2": 10, "item_id#1": 770002}, {"item_count#2": 2, "item_id#1": 11201002}, {"item_count#2": 2, "item_id#1": 12230001}, {"item_count#2": 2000, "item_id#1": 1}, {"item_count#2":…
  1613.7s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 2, "updated_data#1": {"task_id#1": 11121201, "task_type#2": 2}}
  1613.7s s2c   20454 SC_Achievement_Complete_Notify         {"achievement_id#1": 20109, "finish_time#3": 1797931235114, "progress#2": 1}
  1622.7s c2s   10900 CS_Progress_Event_Trigger              {"args#2": ["3131313230343032"], "event#1": 101}
  1622.7s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 111204020000, "progress#3": 1, "task_type#2": 2}
  1622.8s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 111204020100, "progress#3": 1, "task_type#2": 2}
  1622.8s s2c   10901 SC_Progress_Event_Trigger              {"args#3": ["3131313230343032"]}
  1622.9s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 111204020000, "progress#4": 1, "task_type#3": 2}
  1622.9s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111204020100}], "step_id#1": 1112040201}, "is_activated#4": true, "task_id#1": 11120402, "task_type#2": 2}}
  1622.9s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 111204020100, "progress#4": 1, "task_type#3": 2}
  1622.9s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111204020200}, {"action_id#1": 111204020201}, {"action_id#1": 111204020202}, {"action_id#1": 111204020203}], "step_id#1": 111204020…
  1622.9s s2c   10912 SC_Unlock_Condition_Update_Ntf         {"unlock_condition_list#1": ["99c6b90ef580f834eddcb90ef6df8e318db1b90ec5eac38f01fdaaf734c9b6b90ef5bee3bf018dc3dfbf019de780900195eadfbf01858de4bf01ddd9b90e95dbe4bf01859cdfbf01ed97e3bf019d82e5bf018dddeb…
  1624.8s s2c   10404 SC_Money_Update                        {"amount#3": 352, "type#2": 3}
  1624.8s s2c   10217 SC_Award_Show_Ntf                      {"items#1": [{"item_count#2": 1, "item_id#1": 770002}], "source#3": 34, "type#2": 1}
  1630.8s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 111204020250, "progress#3": 1, "task_type#2": 2}
  1631.1s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 111204020250, "progress#4": 1, "task_type#3": 2}
  1631.1s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 3, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 111204020100}], "step_id#1": 1112040201}, "is_activated#4": true, "task_id#1": 11120402, "task_type#2": 2}}
  1631.1s c2s   20910 CS_Clear_Battle_Data_Req               {"battle_keys#2": ["1d"]}
  1631.1s c2s   20910 CS_Clear_Battle_Data_Req               {"battle_keys#2": ["1a"]}
  1631.1s c2s   20910 CS_Clear_Battle_Data_Req               {"battle_keys#2": ["1e"]}
  1631.1s c2s   20910 CS_Clear_Battle_Data_Req               {"battle_keys#2": ["1f"]}
  1631.4s s2c   20911 SC_Clear_Battle_Data_Rsp               {"remaining_count#2": 8}
  1631.4s s2c   20911 SC_Clear_Battle_Data_Rsp               {"remaining_count#2": 7}
  1631.4s s2c   20911 SC_Clear_Battle_Data_Rsp               {"remaining_count#2": 6}
  1631.4s s2c   20911 SC_Clear_Battle_Data_Rsp               {"remaining_count#2": 5}
  1636.2s c2s   20450 CS_Achievement_Query                   
  1636.3s s2c   20451 SC_Achievement_Query                   {"data#2": {"achievement_group_list#2": [{"achievement_group_id#1": 503}, {"achievement_group_id#1": 502}, {"achievement_group_id#1": 501}, {"achievement_group_id#1": 403}, {"achievement_group_id#1": …
  1639.0s c2s   20452 CS_Achievement_Claim_Reward            {"all_achievement_ids#1": ["8d9d01"]}
  1639.1s s2c   10404 SC_Money_Update                        {"amount#3": 357, "type#2": 3}
  1639.1s s2c   10217 SC_Award_Show_Ntf                      {"items#1": [{"item_count#2": 5, "item_id#1": 770002}], "source#3": 16, "type#2": 1}
  1639.1s s2c   20453 SC_Achievement_Claim_Reward            {"all_achievement_ids#2": ["8d9d01"]}
  1641.5s c2s   20452 CS_Achievement_Claim_Reward            {"all_achievement_ids#1": ["aeb902"]}
  1641.6s s2c   10404 SC_Money_Update                        {"amount#3": 367, "type#2": 3}
  1641.6s s2c   10217 SC_Award_Show_Ntf                      {"items#1": [{"item_count#2": 10, "item_id#1": 770002}], "source#3": 16, "type#2": 1}
  1641.6s s2c   20453 SC_Achievement_Claim_Reward            {"all_achievement_ids#2": ["aeb902"]}
  1641.8s s2c   10744 SC_RedPoint_Update_Notify              {"notify_type#1": 2, "updated_static_red_point_list#2": ["d40f"]}
```

## Payload reference

One representative payload per state-changing server message, taken from
its first appearance.

### 10002 `SC_Account_Login`

first seen at 1.6s, 1 times

```json
{"brief_role#6": {"role_id#1": "<redacted>"}, "connect_identify_id#2": "<redacted>", "env#12": "50642d52656c656173652d41534941", "notify_id#11": "70726f645f6f6666696369616c5f61736961", "userid#8": "<redacted>", "world_id#3": 976}
```

### 10008 `SC_Role_Login`

first seen at 2.3s, 1 times

```json
{"login_id#11": "<redacted>", "map_id#5": 900001001001, "time_zone_offset_seconds#10": 28800, "today_first_login#6": true}
```

### 10014 `SC_Enter_Map`

first seen at 3.1s, 4 times

```json
{"map_id#3": 900001001001, "map_info#5": {"current_gametime#1": 1020, "current_weather#2": 3}, "role_id#2": "<redacted>"}
```

### 10017 `SC_Map_Ready_Ntf`

first seen at 3.1s, 4 times

```json
{"last_logout_location#3": {}, "map_id#1": 900001001001}
```

### 10016 `SC_Fin_Enter_Map`

first seen at 3.5s, 4 times

```json
{"last_logout_location#6": {}, "map_id#3": 900001001001, "role_id#2": "<redacted>", "role_info#4": {"base_info#1": {"level_data#10": {"team_level#3": 1, "world_level_cur#2": 1, "world_level_max#1": 1}, "money#11": [{"amount#2": 2000, "type#1": 1}, {"amount#2": 15000, "type#1": 6}], "player_attr#5": [{"attr_type#1": 2, "value_uint32#3": 50}, {"attr_type#1": 3, "value_uint32#3": 240}, {"attr_type#1": 4, "value_int64#4": 0}], "role_id#1": "<redacted>"}, "global_conf#3": {"launch_date#9": "323032352d30342d32342031363a31343a3030", "max_bag_cell#11": 100, "max_silver_creature_cost#6": 100, "max_silver_creature_num#7": 50, "max_stamina#4": 9999, "reward_expire_interval#12": 300, "satiety_limit#2": …
```

### 10744 `SC_RedPoint_Update_Notify`

first seen at 3.6s, 29 times

```json
{"notify_type#1": 1, "updated_dynamic_red_point_list#3": [{"bussiness_ids#2": ["e907fb07"], "red_point_id#1": 19001}, {"bussiness_ids#2": ["b254b154cd53"], "red_point_id#1": 19101}, {"bussiness_ids#2": ["01"], "red_point_id#1": 27301}, {"bussiness_ids#2": ["f307f207eb07ea078708e907fb07fe07"], "red_point_id#1": 19002}, {"bussiness_ids#2": ["a990ec5f"], "red_point_id#1": 5001}, {"bussiness_ids#2": ["07"], "red_point_id#1": 60002}, {"bussiness_ids#2": ["8c8d06914e"], "red_point_id#1": 7001}, {"bussiness_ids#2": ["81b6cd0a"], "red_point_id#1": 29109}, {"bussiness_ids#2": ["01"], "red_point_id#1": 28001}, {"bussiness_ids#2": ["a1d10ca0d10c9fd10c9ed10ca984b90599b6b80581d90cf7f512f8f512c9dca605c99a…
```

### 24521 `SC_DisableFunctionList`

first seen at 4.4s, 4 times

```json
{"system_id_list#2": ["9e03"]}
```

### 21201 `SC_Res_Region_Progress`

first seen at 4.5s, 4 times

```json

```

### 22503 `SC_InteractState_All_Data_RSP`

first seen at 4.5s, 4 times

```json

```

### 10217 `SC_Award_Show_Ntf`

first seen at 36.9s, 34 times

```json
{"items#1": [{"is_new#3": true, "item_count#2": 1, "item_id#1": 22210001}, {"is_new#3": true, "item_count#2": 1, "item_id#1": 22210012}], "source#3": 119, "type#2": 1}
```

### 20802 `SC_Outside_Attrib_Ntf`

first seen at 36.9s, 19 times

```json
{"data#1": {"attrib_data#2": [{"attrib_type#1": 101, "total_base#2": 7056000}, {"attrib_type#1": 102, "total_base#2": 428000}, {"attrib_type#1": 103, "total_base#2": 347000}, {"attrib_type#1": 104, "total_base#2": 500}, {"attrib_type#1": 105, "total_base#2": 5000}, {"attrib_type#1": 113, "total_base#2": 10000}, {"attrib_type#1": 1164, "total_base#2": 1000000}, {"attrib_type#1": 1149, "total_base#2": 10000}, {"attrib_type#1": 1204, "total_base#2": 500}, {"attrib_type#1": 1205, "total_base#2": 5000}, {"attrib_type#1": 1001, "total_base#2": 7056000}, {"attrib_type#1": 1150}], "inst_id#1": 73624064726741249}}
```

### 10912 `SC_Unlock_Condition_Update_Ntf`

first seen at 36.9s, 21 times

```json
{"unlock_condition_list#1": ["8dfcf6349d91e0bf01d9d79430addfe0bf01a5b8e0bf018db4e4bf01eda6debf01f5cddebf01f1d08f13fdf4debf01e5f0e2bf01a5a9e5bf019d82e5bf01ed97e3bf018d91ec5fc9e42a859cdfbf0195dbe4bf01858de4bf01fde5e3bf0195eadfbf018dc3dfbf01f5bee3bf01"]}
```

### 10302 `SC_Task_ProgressUpdate_Ntf`

first seen at 63.9s, 377 times

```json
{"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100010700, "progress#2": 1}], "step_id#1": 1000107}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
```

### 10301 `SC_Task_List`

first seen at 65.8s, 3 times

```json
{"task_data#4": {"processing_tasks#2": [{"current_step#3": {"actions#2": [{"action_id#1": 100011000}], "step_id#1": 1000110}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}, {"current_step#3": {"actions#2": [{"action_id#1": 999800100}], "step_id#1": 9998001}, "is_activated#4": true, "task_id#1": 99980, "task_type#2": 1}, {"current_step#3": {"actions#2": [{"action_id#1": 10010100}], "step_id#1": 100101}, "is_activated#4": true, "task_id#1": 1001, "task_type#2": 2}, {"current_step#3": {"actions#2": [{"action_id#1": 90060100}], "step_id#1": 900601}, "is_activated#4": true, "task_id#1": 9006, "task_type#2": 2}]}}
```

### 10741 `SC_RedPoint_List`

first seen at 65.8s, 3 times

```json
{"dynamic_red_point_list#3": [{"bussiness_ids#2": ["e199cc0a"], "red_point_id#1": 29105}, {"bussiness_ids#2": ["81b6cd0a"], "red_point_id#1": 29109}, {"bussiness_ids#2": ["914e8c8d06"], "red_point_id#1": 7001}, {"bussiness_ids#2": ["a990ec5f"], "red_point_id#1": 5001}, {"bussiness_ids#2": ["01"], "red_point_id#1": 28001}, {"bussiness_ids#2": ["01"], "red_point_id#1": 27301}, {"bussiness_ids#2": ["fe07fb07e9078708ea07eb07f207f307"], "red_point_id#1": 19002}, {"bussiness_ids#2": ["cd53b154b254"], "red_point_id#1": 19101}, {"bussiness_ids#2": ["07"], "red_point_id#1": 60002}, {"bussiness_ids#2": ["fb07e907"], "red_point_id#1": 19001}, {"bussiness_ids#2": ["d1cbcb0adccbcb0a"], "red_point_id#1": …
```

### 10321 `SC_Task_Track_Data_Rsp`

first seen at 65.8s, 3 times

```json

```

### 10911 `SC_Unlock_Data_Get`

first seen at 65.8s, 3 times

```json
{"unlock_condition_list#2": ["8dfcf6349d91e0bf01d9d79430addfe0bf01a5b8e0bf018db4e4bf01eda6debf01f5cddebf01f1d08f13fdf4debf01e5f0e2bf01a5a9e5bf019d82e5bf01ed97e3bf018d91ec5fc9e42a859cdfbf0195dbe4bf01858de4bf01fde5e3bf0195eadfbf018dc3dfbf01f5bee3bf01"], "unlock_feature_list#3": [{"feature_id#1": 43}, {"feature_id#1": 36}, {"feature_id#1": 33}, {"feature_id#1": 31}, {"feature_id#1": 19}, {"feature_id#1": 18}, {"feature_id#1": 1001}, {"feature_id#1": 1009}, {"feature_id#1": 13}, {"feature_id#1": 1012}, {"feature_id#1": 67}, {"feature_id#1": 1011}, {"feature_id#1": 1010}]}
```

### 20801 `SC_Outside_Attrib_Query`

first seen at 65.8s, 3 times

```json
{"data#2": [{"attrib_data#2": [{"attrib_type#1": 101, "total_base#2": 7056000}, {"attrib_type#1": 102, "total_base#2": 428000}, {"attrib_type#1": 103, "total_base#2": 347000}, {"attrib_type#1": 104, "total_base#2": 500}, {"attrib_type#1": 105, "total_base#2": 5000}, {"attrib_type#1": 113, "total_base#2": 10000}, {"attrib_type#1": 1164, "total_base#2": 1000000}, {"attrib_type#1": 1149, "total_base#2": 10000}, {"attrib_type#1": 1204, "total_base#2": 500}, {"attrib_type#1": 1205, "total_base#2": 5000}, {"attrib_type#1": 1001, "total_base#2": 7056000}, {"attrib_type#1": 1150}], "inst_id#1": 73624064726741249}]}
```

### 10102 `SC_Character_List_Rsp`

first seen at 65.8s, 3 times

```json
{"list#2": [{"character_id#2": 1001, "inst_id#1": 73624064726741249, "level#3": 1}]}
```

### 10211 `SC_Item_Bag_Get_List`

first seen at 65.8s, 3 times

```json

```

### 10501 `SC_Talent_Query`

first seen at 65.8s, 3 times

```json
{"infos#2": [{"inst_id#1": 73624064726741249}]}
```

### 23301 `SC_TmpCharacter_List_Rsp`

first seen at 65.8s, 3 times

```json

```

### 10121 `SC_Character_Teams`

first seen at 65.8s, 3 times

```json
{"cur_team#3": {"attrib_data#6": [{"attrib_data#2": [{"attrib_type#1": 101, "total_base#2": 7056000}, {"attrib_type#1": 102, "total_base#2": 428000}, {"attrib_type#1": 103, "total_base#2": 347000}, {"attrib_type#1": 104, "total_base#2": 500}, {"attrib_type#1": 105, "total_base#2": 5000}, {"attrib_type#1": 113, "total_base#2": 10000}, {"attrib_type#1": 1164, "total_base#2": 1000000}, {"attrib_type#1": 1149, "total_base#2": 10000}, {"attrib_type#1": 1204, "total_base#2": 500}, {"attrib_type#1": 1205, "total_base#2": 5000}, {"attrib_type#1": 1001, "total_base#2": 7056000}, {"attrib_type#1": 1150}], "inst_id#1": 73624064726741249}], "character_temporary_liquid#7": [{"chara_uid#1": 73624064726741…
```

### 21501 `SC_Patrol_Monster_Res`

first seen at 65.8s, 3 times

```json

```

### 10601 `SC_Buff_Sync`

first seen at 65.8s, 6 times

```json

```

### 10701 `SC_Case_Data`

first seen at 65.8s, 3 times

```json

```

### 10205 `SC_PlayerAttr_Update_Ntf`

first seen at 65.8s, 4 times

```json
{"update_attrs#1": [{"attr_type#1": 2, "value_uint32#3": 29}]}
```

### 20451 `SC_Achievement_Query`

first seen at 66.6s, 6 times

```json
{"data#2": {"achievement_group_list#2": [{"achievement_group_id#1": 503}, {"achievement_group_id#1": 502}, {"achievement_group_id#1": 501}, {"achievement_group_id#1": 403}, {"achievement_group_id#1": 402}, {"achievement_group_id#1": 401}, {"achievement_group_id#1": 304}, {"achievement_group_id#1": 101}, {"achievement_group_id#1": 205}, {"achievement_group_id#1": 102}, {"achievement_group_id#1": 206}, {"achievement_group_id#1": 103}, {"achievement_group_id#1": 104}, {"achievement_group_id#1": 201}, {"achievement_group_id#1": 202}, {"achievement_group_id#1": 203}, {"achievement_group_id#1": 204}, {"achievement_group_id#1": 504}, {"achievement_group_id#1": 301}, {"achievement_group_id#1": 302},…
```

### 24461 `SC_Npc_Pos_Res`

first seen at 66.8s, 4 times

```json
{"npcs#2": [{"id#1": 20500004, "pos#2": {"x#1": -2012, "y#2": -1647, "z#3": 4276}, "rot#3": {}}, {"id#1": 20500001, "pos#2": {"x#1": -591000, "y#2": 1000, "z#3": -6000}, "rot#3": {}}, {"id#1": 20500002, "pos#2": {"x#1": -193722, "y#2": -10992522, "z#3": -997285}, "rot#3": {}}, {"id#1": 20500003, "pos#2": {"x#1": -36600, "y#2": 7650, "z#3": -2149200}, "rot#3": {"y#2": -9000}}, {"id#1": 971305012, "pos#2": {"x#1": -336169, "y#2": -37067, "z#3": 102686}, "rot#3": {"y#2": 18000}}]}
```

### 23803 `SC_Battle_Verify_Switch_Query_Rsp`

first seen at 66.8s, 3 times

```json
{"report_enabled#1": true}
```

### 10323 `SC_Task_Track_Rsp`

first seen at 67.8s, 3 times

```json
{"task#2": {"task_id#1": 10001, "task_type#2": 1}, "world_map_id#3": 205}
```

### 20001 `SC_SavePoint_Unlock`

first seen at 68.4s, 21 times

```json
{"savepoint_id#2": 20500004}
```

### 20006 `SC_SavePoint_Sync`

first seen at 68.5s, 24 times

```json
{"savepoint_id#2": 20500004}
```

### 10304 `SC_Task_ActionUpdate`

first seen at 85.3s, 166 times

```json
{"action_id#2": 100011000, "progress#4": 1, "task_type#3": 1}
```

### 22505 `SC_InteractState_Update_RSP`

first seen at 170.2s, 9 times

```json
{"interact_state#2": {"inst_id#2": 205001001001, "state#3": 20501, "type#1": 1}}
```

### 23302 `SC_TmpCharacter_Add_Ntf`

first seen at 171.8s, 3 times

```json
{"list#1": [{"attrib_data#4": [{"attrib_type#1": 101, "total_add#4": 3528000, "total_base#2": 19568976}, {"attrib_type#1": 102, "total_add#4": 805500, "total_base#2": 2324405, "total_multi#3": 3230}, {"attrib_type#1": 103, "total_add#4": 248000, "total_base#2": 1335950}, {"attrib_type#1": 104, "total_base#2": 500}, {"attrib_type#1": 105, "total_base#2": 5300}, {"attrib_type#1": 113, "total_base#2": 10000}, {"attrib_type#1": 1164, "total_base#2": 1000000}, {"attrib_type#1": 1149, "total_base#2": 10000}, {"attrib_type#1": 1204, "total_base#2": 500}, {"attrib_type#1": 1205, "total_base#2": 5000}, {"attrib_type#1": 317, "total_base#2": 610}, {"attrib_type#1": 1001, "total_base#2": 23096976}, {"a…
```

### 10133 `SC_Set_Tmp_Team_Rsp`

first seen at 171.8s, 3 times

```json
{"cur_team#4": {"attrib_data#6": [{"attrib_data#2": [{"attrib_type#1": 101, "total_add#4": 3528000, "total_base#2": 19568976}, {"attrib_type#1": 102, "total_add#4": 805500, "total_base#2": 2324405, "total_multi#3": 3230}, {"attrib_type#1": 103, "total_add#4": 248000, "total_base#2": 1335950}, {"attrib_type#1": 104, "total_base#2": 500}, {"attrib_type#1": 105, "total_base#2": 5300}, {"attrib_type#1": 113, "total_base#2": 10000}, {"attrib_type#1": 1164, "total_base#2": 1000000}, {"attrib_type#1": 1149, "total_base#2": 10000}, {"attrib_type#1": 1204, "total_base#2": 500}, {"attrib_type#1": 1205, "total_base#2": 5000}, {"attrib_type#1": 317, "total_base#2": 610}, {"attrib_type#1": 1001, "total_b…
```

### 10913 `SC_Unlock_Feature_Update_Ntf`

first seen at 185.5s, 28 times

```json
{"unlock_feature_list#1": [{"feature_id#1": 43}, {"feature_id#1": 36}, {"feature_id#1": 33}, {"feature_id#1": 31}, {"feature_id#1": 19}, {"feature_id#1": 18}, {"feature_id#1": 56}, {"feature_id#1": 1001}, {"feature_id#1": 1009}, {"feature_id#1": 13}, {"feature_id#1": 1012}, {"feature_id#1": 67}, {"feature_id#1": 1011}, {"feature_id#1": 1010}]}
```

### 10901 `SC_Progress_Event_Trigger`

first seen at 187.3s, 10 times

```json
{"args#3": ["31313031323031"]}
```

### 10404 `SC_Money_Update`

first seen at 187.5s, 35 times

```json
{"amount#3": 1, "type#2": 3}
```

### 20901 `SC_Enter_Battle`

first seen at 282.5s, 3 times

```json
{"battle_field_id#4": 1000001, "battle_type#3": 4, "battle_uid#2": 73624064726286297, "random_seed#5": 1642835819}
```

### 20907 `SC_Start_Battle`

first seen at 282.7s, 3 times

```json
{"battle_field_id#4": 1000001, "battle_type#3": 4, "battle_uid#2": 73624064726286297}
```

### 23303 `SC_TmpCharacter_Del_Ntf`

first seen at 283.9s, 3 times

```json
{"list#1": ["a4e4d487a696e48201"]}
```

### 23801 `SC_Battle_Log_Report`

first seen at 342.4s, 70 times

```json
{"battle_uid#2": 73624064726286297, "segment_id#3": 1}
```

### 20454 `SC_Achievement_Complete_Notify`

first seen at 397.4s, 5 times

```json
{"achievement_id#1": 40109, "finish_time#3": 1797930018840, "progress#2": 10000}
```

### 20903 `SC_Leave_Battle`

first seen at 577.3s, 3 times

```json
{"battle_field_id#4": 1000001, "battle_result#5": 1, "battle_type#3": 4, "battle_uid#2": 73624064726286297}
```

### 20911 `SC_Clear_Battle_Data_Rsp`

first seen at 585.0s, 26 times

```json

```

### 10314 `SC_Task_Accept_Info_Rsp`

first seen at 684.1s, 2 times

```json
{"task_accept_infos#2": [{"task_id#1": 80728, "task_type#2": 1}]}
```

### 23901 `SC_Profile_Full_Data_Rsp`

first seen at 684.1s, 2 times

```json
{"profile_data#2": {"achievement_low_count#17": 4, "character_unlock_count#13": 1, "decoration_id#8": 22240001, "gender#22": 2, "head_frame_id#6": 22220001, "head_icon_id#5": 22210001, "intel_center_level#15": 1, "level#4": 3, "name#2": "<redacted>", "name_code#3": "<redacted>", "platform_data#20": {"channel_name#2": "<redacted>", "channel_uid#3": "<redacted>", "plat_id#1": 3}, "realty_level#16": 1, "uid#1": <ROLE_ID_REDACTED>, "world_level#12": 1}, "unlocked_decoration_list#7": ["81b6cd0a"], "unlocked_head_frame_list#5": ["e199cc0a"], "unlocked_head_icon_list#4": ["d1cbcb0adccbcb0a"]}
```

### 23931 `SC_Player_Level_Reward_Data_Rsp`

first seen at 719.9s, 2 times

```json
{"nodes#2": [{"level#1": 1, "state#3": 2}, {"level#1": 2, "state#3": 2}, {"level#1": 3, "state#3": 2}, {"level#1": 4, "state#3": 1}, {"level#1": 5, "state#3": 1}, {"level#1": 6, "state#3": 1}, {"level#1": 7, "state#3": 1}, {"level#1": 8, "state#3": 1}, {"level#1": 9, "state#3": 1}, {"level#1": 10, "state#3": 1}, {"level#1": 11, "state#3": 1}, {"level#1": 12, "state#3": 1}, {"level#1": 13, "state#3": 1}, {"level#1": 14, "state#3": 1}, {"level#1": 15, "state#3": 1}, {"level#1": 16, "state#3": 1}, {"level#1": 17, "state#3": 1}, {"level#1": 18, "state#3": 1}, {"level#1": 19, "state#3": 1}, {"is_milestone#2": true, "level#1": 20, "state#3": 1}, {"level#1": 21, "state#3": 1}, {"level#1": 22, "stat…
```

### 10212 `SC_Item_Bag_Change_Ntf`

first seen at 722.8s, 12 times

```json
{"items#2": [{"is_new#3": true, "item_id#1": 11201002, "item_num#2": 2}, {"is_new#3": true, "item_id#1": 12230001, "item_num#2": 2}, {"is_new#3": true, "item_id#1": 21900001, "item_num#2": 1}], "reason#1": 112}
```

### 23933 `SC_Player_Level_Reward_Claim_Rsp`

first seen at 722.8s, 2 times

```json
{"claimed_levels#2": ["010203"]}
```

### 20453 `SC_Achievement_Claim_Reward`

first seen at 737.7s, 7 times

```json
{"all_achievement_ids#2": ["a6b902"]}
```

### 23903 `SC_Profile_Query_Rsp`

first seen at 1229.5s, 2 times

```json
{"query_result_list#2": [{"profile_data#2": {"achievement_low_count#17": 5, "character_unlock_count#13": 3, "decoration_id#8": 22240001, "gender#22": 2, "head_frame_id#6": 22220001, "head_icon_id#5": 22210001, "intel_center_level#15": 1, "level#4": 6, "name#2": "<redacted>", "name_code#3": "<redacted>", "platform_data#20": {"channel_name#2": "<redacted>", "channel_uid#3": "<redacted>", "plat_id#1": 3}, "realty_level#16": 1, "uid#1": <ROLE_ID_REDACTED>, "world_level#12": 1}}]}
```


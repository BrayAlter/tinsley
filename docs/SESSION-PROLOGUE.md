# Recorded session reference

Generated from one recorded live session. Nothing here is game data:
bodies are decoded against your own schema extraction, and credential or
identifier fields are redacted. Regenerate it with
`python tools/capture/session_report.py <capture>`.

| | |
| --- | --- |
| capture | `mitm-1797912105-1.log` |
| duration | 511 s |
| application messages | 587 |
| distinct commands | 236 |

## How to read this session

The session runs from login to the opening of the first chapter. It falls into five
phases, and each phase repeats only a handful of commands:

1. **0 to 4 s, entry.** `10001` account login, `10002` answer, `10031` pak key query,
   `10032` keys in five batches, `10007` role login, `10008` answer, `10035` language, then
   the map triad `10013`, `10014`, `10017`, `10015`, `10016`.
2. **4 to 6 s, initial sync.** One burst of read-only queries the client sends on entering a
   map: task list, red points, character list, bag, equipment, constellation, temporary
   characters, teams, guide book, settings, region progress, NPC positions, catalogues and
   shop data. Treat these as the set a new server has to answer to keep the UI quiet.
3. **6 to 370 s, the prologue.** Task step traffic (`10302` progress, `10303`/`10304`
   actions), temporary characters and teams (`23302`, `23303`, `10132`, `10133`), one battle
   (`20900`, `20901`, `20906`, `20907`, then `23800`/`23801` every five seconds until a
   `battle_end` event), achievements pushed by `20454`, and savepoint unlocks `20000`/`20001`.
4. **370 s, handover.** The client clears the temporary team with an empty `10132`; the answer
   carries the owned character's own attributes again. This is where the prologue ends.
5. **370 to 511 s, the first chapter.** Map change to the chapter's field, its own savepoint,
   the unlock bursts `10912`/`10913`, then the meta screens: profile `23900`/`23901`,
   level rewards `23930`/`23931`/`23932`/`23933`, achievements `20450`/`20452`, and the
   reward trio `10404`, `10212`, `10217` for each payout.

The sections below are the full index of what the session used, the same events in
chronological order restricted to the state-changing commands, and one representative payload
for each of those.

## Command index

Every application command the client and the server exchanged in this
session, in order of first appearance.

| first | cmd | name | dir | count |
| --- | --- | --- | --- | --- |
| 0.5s | 10001 | `CS_Account_Login` | c2s 1 | 1 |
| 0.5s | 20017 | `CS_IdleState_Report_Req` | c2s 1 | 1 |
| 0.8s | 10002 | `SC_Account_Login` | s2c 1 | 1 |
| 0.9s | 10031 | `CS_Pak_Key_Query` | c2s 1 | 1 |
| 1.0s | 10032 | `SC_Pak_Key_Ntf` | s2c 5 | 5 |
| 1.3s | 10007 | `CS_Role_Login` | c2s 1 | 1 |
| 1.5s | 10008 | `SC_Role_Login` | s2c 1 | 1 |
| 2.0s | 10035 | `CS_Set_Language_Req` | c2s 2 | 2 |
| 2.0s | 10013 | `CS_Enter_Map` | c2s 2 | 2 |
| 2.2s | 10014 | `SC_Enter_Map` | s2c 2 | 2 |
| 2.2s | 10017 | `SC_Map_Ready_Ntf` | s2c 2 | 2 |
| 3.2s | 10015 | `CS_Fin_Enter_Map` | c2s 2 | 2 |
| 3.3s | 10302 | `SC_Task_ProgressUpdate_Ntf` | s2c 14 | 14 |
| 3.3s | 10016 | `SC_Fin_Enter_Map` | s2c 2 | 2 |
| 3.3s | 20309 | `SC_Charge_Debt_State_Ntf` | s2c 1 | 1 |
| 5.4s | 21800 | `CS_Req_Setting` | c2s 1 | 1 |
| 5.4s | 20014 | `CS_GameTime_Align_Req` | c2s 2 | 2 |
| 5.4s | 10300 | `CS_Task_List` | c2s 2 | 2 |
| 5.4s | 10740 | `CS_RedPoint_List` | c2s 2 | 2 |
| 5.4s | 10320 | `CS_Task_Track_Data_Req` | c2s 2 | 2 |
| 5.4s | 10910 | `CS_Unlock_Data_Get` | c2s 2 | 2 |
| 5.4s | 21400 | `CS_Limit_Group_Req` | c2s 2 | 2 |
| 5.4s | 20800 | `CS_Outside_Attrib_Query` | c2s 2 | 2 |
| 5.4s | 10101 | `CS_Character_List_Req` | c2s 2 | 2 |
| 5.4s | 10210 | `CS_Item_Bag_Get_List` | c2s 2 | 2 |
| 5.4s | 20162 | `CS_Motive_Query` | c2s 2 | 2 |
| 5.4s | 10500 | `CS_Talent_Query` | c2s 2 | 2 |
| 5.4s | 22000 | `CS_Equipment_Data` | c2s 2 | 2 |
| 5.4s | 22800 | `CS_Constellation_Query_Req` | c2s 2 | 2 |
| 5.4s | 23300 | `CS_TmpCharacter_List_Req` | c2s 2 | 2 |
| 5.4s | 10120 | `CS_Character_Teams` | c2s 2 | 2 |
| 5.4s | 10137 | `CS_Character_Guide_Book_Req` | c2s 2 | 2 |
| 5.4s | 10145 | `CS_Character_Override_List_Req` | c2s 2 | 2 |
| 5.4s | 21500 | `CS_Patrol_Monster_Req` | c2s 2 | 2 |
| 5.4s | 21503 | `CS_Patrol_Monster_Pos_Req` | c2s 2 | 2 |
| 5.4s | 10600 | `CS_Buff_Sync` | c2s 4 | 4 |
| 5.4s | 20100 | `CS_Collection_Get_List` | c2s 2 | 2 |
| 5.4s | 21600 | `CS_Req_Horse_Track_Info` | c2s 2 | 2 |
| 5.4s | 22404 | `CS_Rookie_Guide_Infos_Req` | c2s 2 | 2 |
| 5.4s | 21300 | `CS_Req_Guide_Info` | c2s 2 | 2 |
| 5.4s | 24520 | `CS_DisableFunctionList` | c2s 2 | 2 |
| 5.4s | 10700 | `CS_Case_Data` | c2s 2 | 2 |
| 5.4s | 20350 | `CS_Map_Get_All_Targets` | c2s 2 | 2 |
| 5.4s | 21200 | `CS_Req_Region_Progress` | c2s 2 | 2 |
| 5.4s | 22502 | `CS_InteractState_All_Data_REQ` | c2s 2 | 2 |
| 5.4s | 22520 | `CS_Newspaper_All_Req` | c2s 2 | 2 |
| 5.4s | 20310 | `CS_Charge_Debt_State_Req` | c2s 2 | 2 |
| 5.4s | 24161 | `CS_Big_Month_Card_Period_Req` | c2s 2 | 2 |
| 5.4s | 22512 | `CS_Monthly_Card_Reward_Status_REQ` | c2s 2 | 2 |
| 5.4s | 20550 | `CS_Month_Card_Query` | c2s 4 | 4 |
| 5.5s | 21801 | `SC_Res_Setting` | s2c 1 | 1 |
| 5.5s | 20015 | `SC_GameTime_Align_Rsp` | s2c 2 | 2 |
| 5.5s | 10301 | `SC_Task_List` | s2c 2 | 2 |
| 5.5s | 10741 | `SC_RedPoint_List` | s2c 2 | 2 |
| 5.5s | 10321 | `SC_Task_Track_Data_Rsp` | s2c 2 | 2 |
| 5.5s | 10911 | `SC_Unlock_Data_Get` | s2c 2 | 2 |
| 5.5s | 21401 | `SC_Limit_Group_Res` | s2c 2 | 2 |
| 5.5s | 20801 | `SC_Outside_Attrib_Query` | s2c 2 | 2 |
| 5.5s | 10102 | `SC_Character_List_Rsp` | s2c 2 | 2 |
| 5.5s | 10211 | `SC_Item_Bag_Get_List` | s2c 2 | 2 |
| 5.5s | 20163 | `SC_Motive_Query` | s2c 2 | 2 |
| 5.5s | 10501 | `SC_Talent_Query` | s2c 2 | 2 |
| 5.5s | 22001 | `SC_Equipment_Data` | s2c 2 | 2 |
| 5.5s | 22801 | `SC_Constellation_Query_Rsp` | s2c 2 | 2 |
| 5.5s | 23301 | `SC_TmpCharacter_List_Rsp` | s2c 2 | 2 |
| 5.5s | 10121 | `SC_Character_Teams` | s2c 2 | 2 |
| 5.5s | 10138 | `SC_Character_Guide_Book_Rsp` | s2c 2 | 2 |
| 5.5s | 10146 | `SC_Character_Override_List_Rsp` | s2c 2 | 2 |
| 5.5s | 21501 | `SC_Patrol_Monster_Res` | s2c 2 | 2 |
| 5.5s | 21504 | `SC_Patrol_Monster_Pos_Res` | s2c 2 | 2 |
| 5.5s | 10601 | `SC_Buff_Sync` | s2c 4 | 4 |
| 5.5s | 20101 | `SC_Collection_Get_List` | s2c 2 | 2 |
| 5.5s | 21601 | `SC_Res_Horse_Track_Info` | s2c 2 | 2 |
| 5.5s | 22405 | `SC_Rookie_Guide_Infos_Res` | s2c 2 | 2 |
| 5.5s | 21301 | `SC_Res_Guide_Info` | s2c 2 | 2 |
| 5.5s | 24521 | `SC_DisableFunctionList` | s2c 2 | 2 |
| 5.5s | 10701 | `SC_Case_Data` | s2c 2 | 2 |
| 5.5s | 20351 | `SC_Map_Get_All_Targets` | s2c 2 | 2 |
| 5.5s | 21201 | `SC_Res_Region_Progress` | s2c 2 | 2 |
| 5.5s | 22503 | `SC_InteractState_All_Data_RSP` | s2c 2 | 2 |
| 5.5s | 22521 | `SC_Newspaper_All_Rsp` | s2c 2 | 2 |
| 5.5s | 10205 | `SC_PlayerAttr_Update_Ntf` | s2c 2 | 2 |
| 5.6s | 20311 | `SC_Charge_Debt_State_Rsp` | s2c 2 | 2 |
| 5.6s | 24162 | `SC_Big_Month_Card_Period_Rsp` | s2c 2 | 2 |
| 5.6s | 22513 | `SC_Monthly_Card_Reward_Status_RSP` | s2c 2 | 2 |
| 5.6s | 20551 | `SC_Month_Card_Query` | s2c 4 | 4 |
| 6.4s | 21802 | `CS_Req_Set_Setting` | c2s 3 | 3 |
| 6.5s | 21803 | `SC_Res_Set_Setting` | s2c 3 | 3 |
| 6.9s | 10322 | `CS_Task_Track_Req` | c2s 2 | 2 |
| 6.9s | 20450 | `CS_Achievement_Query` | c2s 3 | 3 |
| 6.9s | 24460 | `CS_Npc_Pos_Req` | c2s 2 | 2 |
| 6.9s | 20019 | `CS_Expose_Get_Line_Data` | c2s 2 | 2 |
| 6.9s | 20023 | `CS_Expose_Get_Region_Count` | c2s 2 | 2 |
| 7.0s | 10810 | `CS_Urban_Memory_Get_Data` | c2s 2 | 2 |
| 7.0s | 10824 | `CS_Urban_Memory_Get_Track_Req` | c2s 2 | 2 |
| 7.0s | 20850 | `CS_Sign_Gift_List_Req` | c2s 2 | 2 |
| 7.0s | 23802 | `CS_Battle_Verify_Switch_Query_Req` | c2s 2 | 2 |
| 7.0s | 10323 | `SC_Task_Track_Rsp` | s2c 2 | 2 |
| 7.1s | 20305 | `CS_Charge_Goods_List` | c2s 2 | 2 |
| 7.2s | 20908 | `CS_Get_Battle_Data_Req` | c2s 1 | 1 |
| 7.2s | 20451 | `SC_Achievement_Query` | s2c 3 | 3 |
| 7.2s | 24461 | `SC_Npc_Pos_Res` | s2c 2 | 2 |
| 7.2s | 20020 | `SC_Expose_Get_Line_Data` | s2c 2 | 2 |
| 7.2s | 20024 | `SC_Expose_Get_Region_Count` | s2c 2 | 2 |
| 7.2s | 10811 | `SC_Urban_Memory_Get_Data` | s2c 2 | 2 |
| 7.2s | 10825 | `SC_Urban_Memory_Get_Track_Rsp` | s2c 2 | 2 |
| 7.2s | 20851 | `SC_Sign_Gift_List_Rsp` | s2c 2 | 2 |
| 7.2s | 23803 | `SC_Battle_Verify_Switch_Query_Rsp` | s2c 2 | 2 |
| 7.4s | 20306 | `SC_Charge_Goods_List` | s2c 2 | 2 |
| 7.4s | 20909 | `SC_Get_Battle_Data_Rsp` | s2c 1 | 1 |
| 10.0s | 10303 | `CS_Task_ActionUpdate` | c2s 27 | 27 |
| 10.0s | 22506 | `CS_InteractState_Del_REQ` | c2s 3 | 3 |
| 10.0s | 22518 | `CS_Text_Mask_Query_Req` | c2s 2 | 2 |
| 10.0s | 20900 | `CS_Enter_Battle` | c2s 1 | 1 |
| 10.1s | 10304 | `SC_Task_ActionUpdate` | s2c 24 | 24 |
| 10.3s | 10132 | `CS_Set_Tmp_Team_Req` | c2s 3 | 3 |
| 10.3s | 22507 | `SC_InteractState_Del_RSP` | s2c 3 | 3 |
| 10.3s | 22519 | `SC_Text_Mask_Query_Rsp` | s2c 2 | 2 |
| 10.3s | 20901 | `SC_Enter_Battle` | s2c 1 | 1 |
| 10.3s | 20906 | `CS_Start_Battle` | c2s 1 | 1 |
| 10.4s | 23302 | `SC_TmpCharacter_Add_Ntf` | s2c 3 | 3 |
| 10.4s | 10133 | `SC_Set_Tmp_Team_Rsp` | s2c 3 | 3 |
| 10.4s | 20802 | `SC_Outside_Attrib_Ntf` | s2c 8 | 8 |
| 10.5s | 20005 | `CS_SavePoint_Sync` | c2s 3 | 3 |
| 10.5s | 20907 | `SC_Start_Battle` | s2c 1 | 1 |
| 10.7s | 20006 | `SC_SavePoint_Sync` | s2c 3 | 3 |
| 11.7s | 23303 | `SC_TmpCharacter_Del_Ntf` | s2c 3 | 3 |
| 89.1s | 20027 | `CS_Req_Check_Teleport` | c2s 4 | 4 |
| 89.1s | 22504 | `CS_InteractState_Update_REQ` | c2s 4 | 4 |
| 89.2s | 23800 | `CS_Battle_Log_Report` | c2s 49 | 49 |
| 89.3s | 20028 | `SC_Res_Check_Teleport` | s2c 4 | 4 |
| 89.4s | 22505 | `SC_InteractState_Update_RSP` | s2c 4 | 4 |
| 89.4s | 23801 | `SC_Battle_Log_Report` | s2c 49 | 49 |
| 119.4s | 24152 | `SC_Big_Month_Card_Data_Ntf` | s2c 1 | 1 |
| 149.4s | 20454 | `SC_Achievement_Complete_Notify` | s2c 3 | 3 |
| 149.6s | 10744 | `SC_RedPoint_Update_Notify` | s2c 6 | 6 |
| 164.4s | 10900 | `CS_Progress_Event_Trigger` | c2s 2 | 2 |
| 164.5s | 10912 | `SC_Unlock_Condition_Update_Ntf` | s2c 3 | 3 |
| 164.5s | 10901 | `SC_Progress_Event_Trigger` | s2c 2 | 2 |
| 321.8s | 20902 | `CS_Leave_Battle` | c2s 1 | 1 |
| 322.0s | 10115 | `SC_Temporary_Liquid_Pool_Ntf` | s2c 1 | 1 |
| 322.0s | 20903 | `SC_Leave_Battle` | s2c 1 | 1 |
| 329.6s | 20910 | `CS_Clear_Battle_Data_Req` | c2s 1 | 1 |
| 329.7s | 20911 | `SC_Clear_Battle_Data_Rsp` | s2c 1 | 1 |
| 371.3s | 20000 | `CS_SavePoint_Unlock` | c2s 2 | 2 |
| 371.4s | 20001 | `SC_SavePoint_Unlock` | s2c 2 | 2 |
| 417.3s | 24052 | `SC_Store_Goods_List_Ntf` | s2c 2 | 2 |
| 419.4s | 24320 | `CS_Vehicle_Data_Req` | c2s 1 | 1 |
| 419.4s | 24326 | `CS_Vehicle_Horse_Param_Req` | c2s 1 | 1 |
| 419.4s | 23970 | `CS_WorldSkillTree_Data_Req` | c2s 2 | 2 |
| 419.4s | 24500 | `CS_NpcInteractRecord_Get_Data` | c2s 1 | 1 |
| 419.4s | 21900 | `CS_Compose_Get_Recipes` | c2s 1 | 1 |
| 419.4s | 23960 | `CS_LockPicking_Data_Req` | c2s 1 | 1 |
| 419.4s | 20703 | `CS_Dungeons_Full_Data` | c2s 1 | 1 |
| 419.4s | 21150 | `CS_Daily_Mission_Query` | c2s 1 | 1 |
| 419.4s | 24303 | `CS_Furniture_Get_Inventory_Req` | c2s 1 | 1 |
| 419.4s | 24480 | `CS_BlindboxActivity_Data_Req` | c2s 1 | 1 |
| 419.4s | 21206 | `CS_Req_Unlocked_Wind_Roads` | c2s 1 | 1 |
| 419.4s | 21100 | `CS_Battle_Pass_Data` | c2s 1 | 1 |
| 419.4s | 10930 | `CS_Compendium_Get_Data` | c2s 1 | 1 |
| 419.4s | 23000 | `CS_Letter_All_Req` | c2s 1 | 1 |
| 419.4s | 23102 | `CS_Hunt_Book_Query_Req` | c2s 1 | 1 |
| 419.4s | 23400 | `CS_Intel_Risk_Value_Req` | c2s 1 | 1 |
| 419.4s | 23403 | `CS_Favorite_Gameplay_Full_Req` | c2s 1 | 1 |
| 419.4s | 23407 | `CS_Intel_Center_Info_Req` | c2s 1 | 1 |
| 419.4s | 10313 | `CS_Task_Accept_Info_Req` | c2s 1 | 1 |
| 419.4s | 23900 | `CS_Profile_Full_Data_Req` | c2s 1 | 1 |
| 419.4s | 23980 | `CS_Chat_Get_Conv_List` | c2s 1 | 1 |
| 419.5s | 24321 | `SC_Vehicle_Data_Rsp` | s2c 1 | 1 |
| 419.5s | 24327 | `SC_Vehicle_Horse_Param_Rsp` | s2c 1 | 1 |
| 419.5s | 23971 | `SC_WorldSkillTree_Data_Rsp` | s2c 2 | 2 |
| 419.5s | 24501 | `SC_NpcInteractRecord_Get_Data` | s2c 1 | 1 |
| 419.5s | 21901 | `SC_Compose_Get_Recipes` | s2c 1 | 1 |
| 419.5s | 23961 | `SC_LockPicking_Data_Rsp` | s2c 1 | 1 |
| 419.6s | 23981 | `SC_Chat_Get_Conv_List` | s2c 1 | 1 |
| 419.6s | 20704 | `SC_Dungeons_Full_Data` | s2c 1 | 1 |
| 419.6s | 21151 | `SC_Daily_Mission_Query` | s2c 1 | 1 |
| 419.6s | 24304 | `SC_Furniture_Get_Inventory_Rsp` | s2c 1 | 1 |
| 419.6s | 24481 | `SC_BlindboxActivity_Data_Rsp` | s2c 1 | 1 |
| 419.6s | 21207 | `SC_Res_Unlocked_Wind_Roads` | s2c 1 | 1 |
| 419.6s | 21101 | `SC_Battle_Pass_Data` | s2c 1 | 1 |
| 419.6s | 10931 | `SC_Compendium_Get_Data` | s2c 1 | 1 |
| 419.6s | 23001 | `SC_Letter_All_Rsp` | s2c 1 | 1 |
| 419.6s | 23103 | `SC_Hunt_Book_Query_Rsp` | s2c 1 | 1 |
| 419.6s | 23401 | `SC_Intel_Risk_Value_Rsp` | s2c 1 | 1 |
| 419.6s | 23404 | `SC_Favorite_Gameplay_Full_Rsp` | s2c 1 | 1 |
| 419.6s | 23408 | `SC_Intel_Center_Info_Rsp` | s2c 1 | 1 |
| 419.6s | 10314 | `SC_Task_Accept_Info_Rsp` | s2c 1 | 1 |
| 419.6s | 23901 | `SC_Profile_Full_Data_Rsp` | s2c 1 | 1 |
| 420.2s | 20500 | `CS_House_Info_Req` | c2s 1 | 1 |
| 420.2s | 22700 | `CS_Wanted_Talent_Req` | c2s 1 | 1 |
| 420.2s | 21700 | `CS_Activity_List_Req` | c2s 1 | 1 |
| 420.2s | 22300 | `CS_Req_Affinity_Info` | c2s 1 | 1 |
| 420.2s | 10400 | `CS_Shop_Goods` | c2s 1 | 1 |
| 420.2s | 22913 | `CS_Wanted_Gem_Chain_Req` | c2s 1 | 1 |
| 420.4s | 20501 | `SC_House_Info_Rsp` | s2c 1 | 1 |
| 420.4s | 22701 | `SC_Wanted_Talent_Rsp` | s2c 1 | 1 |
| 420.4s | 21701 | `SC_Activity_List_Res` | s2c 1 | 1 |
| 420.4s | 22301 | `SC_Res_Affinity_Info` | s2c 1 | 1 |
| 420.4s | 10401 | `SC_Shop_Goods` | s2c 1 | 1 |
| 420.4s | 22914 | `SC_Wanted_Gem_Chain_Rsp` | s2c 1 | 1 |
| 421.1s | 20008 | `CS_Expose_Get_Monster_List` | c2s 2 | 2 |
| 421.2s | 24032 | `CS_Friend_Setting_List_Req` | c2s 1 | 1 |
| 421.2s | 24034 | `CS_Friend_Update_Setting_Req` | c2s 1 | 1 |
| 421.2s | 22525 | `CS_Follow_Reward_Req` | c2s 1 | 1 |
| 421.2s | 20009 | `SC_Expose_Get_Monster_List` | s2c 2 | 2 |
| 421.3s | 24033 | `SC_Friend_Setting_List_Rsp` | s2c 1 | 1 |
| 421.3s | 24035 | `SC_Friend_Update_Setting_Rsp` | s2c 1 | 1 |
| 421.3s | 22526 | `SC_Follow_Reward_Rsp` | s2c 1 | 1 |
| 421.4s | 10742 | `CS_RedPoint_MarkRead` | c2s 4 | 4 |
| 421.6s | 10036 | `SC_Set_Language_Rsp` | s2c 1 | 1 |
| 421.6s | 10743 | `SC_RedPoint_MarkRead` | s2c 4 | 4 |
| 423.0s | 20600 | `CS_Mail_Get_List` | c2s 1 | 1 |
| 423.2s | 20601 | `SC_Mail_Get_List` | s2c 1 | 1 |
| 443.9s | 10913 | `SC_Unlock_Feature_Update_Ntf` | s2c 2 | 2 |
| 443.9s | 23002 | `SC_Letter_Recv_Ntf` | s2c 1 | 1 |
| 460.4s | 23930 | `CS_Player_Level_Reward_Data_Req` | c2s 1 | 1 |
| 460.5s | 23931 | `SC_Player_Level_Reward_Data_Rsp` | s2c 1 | 1 |
| 462.8s | 23932 | `CS_Player_Level_Reward_Claim_Req` | c2s 1 | 1 |
| 462.9s | 10404 | `SC_Money_Update` | s2c 7 | 7 |
| 462.9s | 10212 | `SC_Item_Bag_Change_Ntf` | s2c 1 | 1 |
| 462.9s | 10217 | `SC_Award_Show_Ntf` | s2c 5 | 5 |
| 462.9s | 23933 | `SC_Player_Level_Reward_Claim_Rsp` | s2c 1 | 1 |
| 467.7s | 23009 | `CS_Letter_Mark_Page_Opened_Req` | c2s 1 | 1 |
| 467.7s | 23003 | `CS_Letter_Read_Req` | c2s 1 | 1 |
| 467.8s | 23010 | `SC_Letter_Mark_Page_Opened_Rsp` | s2c 1 | 1 |
| 467.9s | 23004 | `SC_Letter_Read_Rsp` | s2c 1 | 1 |
| 478.4s | 20452 | `CS_Achievement_Claim_Reward` | c2s 4 | 4 |
| 478.5s | 20453 | `SC_Achievement_Claim_Reward` | s2c 4 | 4 |
| 492.4s | 24000 | `CS_Friend_List_Req` | c2s 1 | 1 |
| 492.6s | 24001 | `SC_Friend_List_Rsp` | s2c 1 | 1 |
| 492.6s | 24002 | `CS_Friend_Received_ApplyList_Req` | c2s 1 | 1 |
| 492.7s | 24003 | `SC_Friend_Received_ApplyList_Rsp` | s2c 1 | 1 |
| 493.8s | 23902 | `CS_Profile_Query_Req` | c2s 2 | 2 |
| 494.0s | 23903 | `SC_Profile_Query_Rsp` | s2c 2 | 2 |
| 511.4s | 10011 | `CS_Role_Logout` | c2s 1 | 1 |

## State spine

Only the commands that move state, in order, one line each:

```
     0.5s c2s   10001 CS_Account_Login                       {"appid#6": "<redacted>", "auth_ver#13": "5633", "channel_name#7": "<redacted>", "channel_token#8": "<redacted>", "channel_uid#10": "<redacted>", "dcsession_id#21": "<redacted>", "device_info#24": "<r…
     0.8s s2c   10002 SC_Account_Login                       {"brief_role#6": {"role_id#1": "<redacted>"}, "connect_identify_id#2": "<redacted>", "env#12": "50642d52656c656173652d41534941", "notify_id#11": "70726f645f6f6666696369616c5f61736961", "userid#8": "<r…
     1.3s c2s   10007 CS_Role_Login                          {"role_id#1": "<redacted>"}
     1.5s s2c   10008 SC_Role_Login                          {"current_savepoint#7": 20500001, "is_inited_name#9": true, "login_id#11": "<redacted>", "map_id#5": 205001001001, "time_zone_offset_seconds#10": 28800}
     2.0s c2s   10013 CS_Enter_Map                           {"map_id#2": 205001001001, "map_type#3": 0, "next_return_pos#6": 0, "role_id#1": "<redacted>"}
     2.2s s2c   10014 SC_Enter_Map                           {"map_id#3": 205001001001, "map_info#5": {"current_gametime#1": 17, "current_weather#2": 2}, "role_id#2": "<redacted>"}
     2.2s s2c   10017 SC_Map_Ready_Ntf                       {"current_savepoint#4": 20500001, "last_logout_location#3": {"x#1": -8543, "y#2": -1409, "z#3": 1705}, "map_id#1": 205001001001, "unlocked_savepoints#6": ["a49ce309a19ce309"]}
     3.2s c2s   10015 CS_Fin_Enter_Map                       {"map_id#2": 205001001001, "map_type#3": 0, "role_id#1": "<redacted>"}
     3.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updateType#2": 3, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100017700}, {"action_id#1": 100017701}, {"action_id#1": 100017702}, {"action_id#1": 100017703}, {"action_id#1": …
     3.3s s2c   10016 SC_Fin_Enter_Map                       {"current_savepoint#7": 20500001, "last_logout_location#6": {"x#1": -8543, "y#2": -1409, "z#3": 1705}, "map_id#3": 205001001001, "role_id#2": "<redacted>", "role_info#4": {"base_info#1": {"gender#4": …
     5.4s c2s   10300 CS_Task_List                           
     5.4s c2s   10320 CS_Task_Track_Data_Req                 
     5.4s c2s   20800 CS_Outside_Attrib_Query                
     5.4s c2s   10210 CS_Item_Bag_Get_List                   
     5.4s c2s   23300 CS_TmpCharacter_List_Req               
     5.4s c2s   10120 CS_Character_Teams                     
     5.4s c2s   21500 CS_Patrol_Monster_Req                  
     5.4s c2s   10600 CS_Buff_Sync                           
     5.4s c2s   24520 CS_DisableFunctionList                 
     5.4s c2s   21200 CS_Req_Region_Progress                 
     5.4s c2s   22502 CS_InteractState_All_Data_REQ          
     5.5s s2c   10301 SC_Task_List                           {"task_data#4": {"processing_tasks#2": [{"current_step#3": {"actions#2": [{"action_id#1": 100017700}, {"action_id#1": 100017701}, {"action_id#1": 100017702}, {"action_id#1": 100017703}, {"action_id#1"…
     5.5s s2c   10741 SC_RedPoint_List                       {"dynamic_red_point_list#3": [{"bussiness_ids#2": ["e199cc0a"], "red_point_id#1": 29105}, {"bussiness_ids#2": ["81b6cd0a"], "red_point_id#1": 29109}, {"bussiness_ids#2": ["8c8d06"], "red_point_id#1": …
     5.5s s2c   10321 SC_Task_Track_Data_Rsp                 {"tracked#1": [{"task#2": {"task_id#1": 10001, "task_type#2": 1}, "world_map_id#1": 205}]}
     5.5s s2c   10911 SC_Unlock_Data_Get                     {"unlock_condition_list#2": ["bd85ba0eb1beb90e9d91e0bf01d9d79430addfe0bf01a5b8e0bf0185d2f7348db4e4bf01eda6debf01f5cddebf01f1d08f13fdf4debf01e5f0e2bf01a5a9e5bf018dddebc6019d82e5bf01ed97e3bf018d91ec5fc9…
     5.5s s2c   20801 SC_Outside_Attrib_Query                {"data#2": [{"attrib_data#2": [{"attrib_type#1": 101, "total_base#2": 7056000}, {"attrib_type#1": 102, "total_base#2": 428000}, {"attrib_type#1": 103, "total_base#2": 347000}, {"attrib_type#1": 104, "…
     5.5s s2c   10102 SC_Character_List_Rsp                  {"list#2": [{"character_id#2": 1002, "inst_id#1": 74793945098232184, "level#3": 1}]}
     5.5s s2c   10211 SC_Item_Bag_Get_List                   
     5.5s s2c   10501 SC_Talent_Query                        {"infos#2": [{"inst_id#1": 74793945098232184}]}
     5.5s s2c   23301 SC_TmpCharacter_List_Rsp               
     5.5s s2c   10121 SC_Character_Teams                     {"cur_team#3": {"attrib_data#6": [{"attrib_data#2": [{"attrib_type#1": 101, "total_base#2": 7056000}, {"attrib_type#1": 102, "total_base#2": 428000}, {"attrib_type#1": 103, "total_base#2": 347000}, {"…
     5.5s s2c   21501 SC_Patrol_Monster_Res                  
     5.5s s2c   10601 SC_Buff_Sync                           
     5.5s s2c   24521 SC_DisableFunctionList                 {"system_id_list#2": ["9e03"]}
     5.5s s2c   10701 SC_Case_Data                           
     5.5s s2c   21201 SC_Res_Region_Progress                 
     5.5s s2c   22503 SC_InteractState_All_Data_RSP          {"interact_states#1": [{"inst_id#2": 205001001001, "state#3": 20501, "type#1": 1}]}
     5.5s s2c   10205 SC_PlayerAttr_Update_Ntf               {"update_attrs#1": [{"attr_type#1": 2, "value_uint32#3": 1}]}
     6.9s c2s   10322 CS_Task_Track_Req                      {"task#1": {"task_id#1": 10001, "task_type#2": 1}, "world_map_id#2": 205}
     6.9s c2s   20450 CS_Achievement_Query                   
     6.9s c2s   24460 CS_Npc_Pos_Req                         {"map_ids#1": ["a9908cd8fb05"]}
     7.0s c2s   23802 CS_Battle_Verify_Switch_Query_Req      
     7.0s s2c   10323 SC_Task_Track_Rsp                      {"task#2": {"task_id#1": 10001, "task_type#2": 1}, "world_map_id#3": 205}
     7.2s s2c   20451 SC_Achievement_Query                   {"data#2": {"achievement_group_list#2": [{"achievement_group_id#1": 503}, {"achievement_group_id#1": 502}, {"achievement_group_id#1": 501}, {"achievement_group_id#1": 403}, {"achievement_group_id#1": …
     7.2s s2c   24461 SC_Npc_Pos_Res                         {"npcs#2": [{"id#1": 20500004, "pos#2": {"x#1": -2012, "y#2": -1647, "z#3": 4276}, "rot#3": {}}, {"id#1": 20500001, "pos#2": {"x#1": -591000, "y#2": 1000, "z#3": -6000}, "rot#3": {}}, {"id#1": 2050000…
     7.2s s2c   23803 SC_Battle_Verify_Switch_Query_Rsp      {"report_enabled#1": true}
    10.0s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100017700, "progress#3": 1, "task_type#2": 1}
    10.0s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100017701, "progress#3": 1, "task_type#2": 1}
    10.0s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100017702, "progress#3": 1, "task_type#2": 1}
    10.0s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100017703, "progress#3": 1, "task_type#2": 1}
    10.0s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100017704, "progress#3": 1, "task_type#2": 1}
    10.0s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100017705, "progress#3": 1, "task_type#2": 1}
    10.0s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100017601, "progress#3": 1, "task_type#2": 1}
    10.0s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100017602, "progress#3": 1, "task_type#2": 1}
    10.0s c2s   10600 CS_Buff_Sync                           
    10.0s c2s   20900 CS_Enter_Battle                        {"battle_field_id#2": 1000001, "battle_play_id#6": 100017601, "battle_type#1": 4}
    10.1s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100017700, "progress#4": 1, "task_type#3": 1}
    10.3s c2s   10132 CS_Set_Tmp_Team_Req                    {"team_src#2": {"src#1": 100010146, "src_ext#2": 1}, "team_type#1": 6}
    10.3s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100017701, "progress#4": 1, "task_type#3": 1}
    10.3s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100017702, "progress#4": 1, "task_type#3": 1}
    10.3s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100017703, "progress#4": 1, "task_type#3": 1}
    10.3s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100017704, "progress#4": 1, "task_type#3": 1}
    10.3s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100017705, "progress#4": 1, "task_type#3": 1}
    10.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100017600}, {"action_id#1": 100017601}, {"action_id#1": 100017602}], "step_id#1": 1000176}, "is_activated#4": true, "task_id#1": 10…
    10.3s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100017601, "progress#4": 1, "task_type#3": 1}
    10.3s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100017602, "progress#4": 1, "task_type#3": 1}
    10.3s s2c   10601 SC_Buff_Sync                           
    10.3s s2c   20901 SC_Enter_Battle                        {"battle_field_id#4": 1000001, "battle_type#3": 4, "battle_uid#2": 74749964632946797, "random_seed#5": 1642260703}
    10.3s c2s   20906 CS_Start_Battle                        {"battle_field_id#3": 1000001, "battle_type#2": 4, "battle_uid#1": 74749964632946797}
    10.4s s2c   23302 SC_TmpCharacter_Add_Ntf                {"list#1": [{"attrib_data#4": [{"attrib_type#1": 101, "total_add#4": 3528000, "total_base#2": 19568976}, {"attrib_type#1": 102, "total_add#4": 805500, "total_base#2": 2324405, "total_multi#3": 3230}, …
    10.4s s2c   10133 SC_Set_Tmp_Team_Rsp                    {"cur_team#4": {"attrib_data#6": [{"attrib_data#2": [{"attrib_type#1": 101, "total_add#4": 3528000, "total_base#2": 19568976}, {"attrib_type#1": 102, "total_add#4": 805500, "total_base#2": 2324405, "t…
    10.4s s2c   20802 SC_Outside_Attrib_Ntf                  {"data#1": {"attrib_data#2": [{"attrib_type#1": 101, "total_add#4": 3528000, "total_base#2": 19568976}, {"attrib_type#1": 102, "total_add#4": 805500, "total_base#2": 2324405, "total_multi#3": 3230}, {…
    10.4s s2c   20802 SC_Outside_Attrib_Ntf                  {"data#1": {"attrib_data#2": [{"attrib_type#1": 101, "total_base#2": 7056000}, {"attrib_type#1": 102, "total_base#2": 428000}, {"attrib_type#1": 103, "total_base#2": 347000}, {"attrib_type#1": 104, "t…
    10.5s c2s   20005 CS_SavePoint_Sync                      {"savepoint_id#1": 20500001}
    10.5s s2c   20907 SC_Start_Battle                        {"battle_field_id#4": 1000001, "battle_type#3": 4, "battle_uid#2": 74749964632946797}
    10.7s s2c   20006 SC_SavePoint_Sync                      {"savepoint_id#2": 20500001}
    11.5s c2s   10132 CS_Set_Tmp_Team_Req                    {"team_src#2": {"src#1": 100010135, "src_ext#2": 1}, "team_type#1": 6}
    11.7s s2c   23303 SC_TmpCharacter_Del_Ntf                {"list#1": ["defdc787a696e48401"]}
    11.7s s2c   23302 SC_TmpCharacter_Add_Ntf                {"list#1": [{"attrib_data#4": [{"attrib_type#1": 101, "total_add#4": 10584000, "total_base#2": 43524744}, {"attrib_type#1": 102, "total_add#4": 2334500, "total_base#2": 5082323, "total_multi#3": 4500}…
    11.7s s2c   23302 SC_TmpCharacter_Add_Ntf                {"list#1": [{"attrib_data#4": [{"attrib_type#1": 101, "total_add#4": 10584000, "total_base#2": 43524744}, {"attrib_type#1": 102, "total_add#4": 2334500, "total_base#2": 5082323, "total_multi#3": 4500}…
    11.7s s2c   10133 SC_Set_Tmp_Team_Rsp                    {"cur_team#4": {"attrib_data#6": [{"attrib_data#2": [{"attrib_type#1": 101, "total_add#4": 10584000, "total_base#2": 43524744}, {"attrib_type#1": 102, "total_add#4": 2334500, "total_base#2": 5082323, …
    11.7s s2c   20802 SC_Outside_Attrib_Ntf                  {"data#1": {"attrib_data#2": [{"attrib_type#1": 101, "total_add#4": 10584000, "total_base#2": 43524744}, {"attrib_type#1": 102, "total_add#4": 2334500, "total_base#2": 5082323, "total_multi#3": 4500},…
    11.7s s2c   20802 SC_Outside_Attrib_Ntf                  {"data#1": {"attrib_data#2": [{"attrib_type#1": 101, "total_add#4": 10584000, "total_base#2": 43524744}, {"attrib_type#1": 102, "total_add#4": 2334500, "total_base#2": 5082323, "total_multi#3": 4500},…
    11.7s s2c   20802 SC_Outside_Attrib_Ntf                  {"data#1": {"attrib_data#2": [{"attrib_type#1": 101, "total_base#2": 7056000}, {"attrib_type#1": 102, "total_base#2": 428000}, {"attrib_type#1": 103, "total_base#2": 347000}, {"attrib_type#1": 104, "t…
    89.1s c2s   22504 CS_InteractState_Update_REQ            {"interact_state#1": {"inst_id#2": 205001001001, "state#3": 20501, "type#1": 1}}
    89.2s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 17845, "segment_id#2": 1, "start_frame#3": 17844, "state#6": {"characters#4": [{"attrib_data#2": [{"attrib_type#1": 1, "value#2": 54108744}, {"attrib…
    89.4s s2c   22505 SC_InteractState_Update_RSP            {"interact_state#2": {"inst_id#2": 205001001001, "state#3": 20501, "type#1": 1}}
    89.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 1}
    94.2s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 18342, "events#5": [{"add_affix#12": {"affix_atom_ids#3": ["a9902baa902b"], "affix_id#2": 7066, "character_id#4": 1001, "inst_id#1": 7474996463337443…
    94.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 2}
    95.1s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100017600, "progress#3": 1, "task_type#2": 1}
    95.2s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100018000, "progress#3": 1, "task_type#2": 1}
    95.2s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100018300, "progress#3": 1, "task_type#2": 1}
    95.2s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100017600, "progress#4": 1, "task_type#3": 1}
    95.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100018000}], "step_id#1": 1000180}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
    95.3s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100018000, "progress#4": 1, "task_type#3": 1}
    95.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100018300}], "step_id#1": 1000183}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
    95.3s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100018300, "progress#4": 1, "task_type#3": 1}
    95.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100018600}], "step_id#1": 1000186}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
    99.2s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 18935, "events#5": [{"frame_id#1": 18436, "seq_in_frame#3": 1, "skill_cast#10": {"character_id#4": 70101, "inst_id#1": 7010101, "skill_id#2": 7010101…
    99.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 3}
   104.2s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 19494, "events#5": [{"attack_hit#15": {"attack_info_id#3": 3392, "attack_source_id#8": 70101017, "attack_source_type#7": 1, "attack_uid#2": 2, "chara…
   104.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 4}
   109.2s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 20030, "events#5": [{"frame_id#1": 19773, "seq_in_frame#3": 1, "skill_cast#10": {"character_id#4": 1002, "inst_id#1": 74749964633374433, "skill_id#2"…
   109.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 5}
   114.2s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 20605, "events#5": [{"attack_hit#15": {"attack_info_id#3": 1314, "attack_source_id#8": 10021031, "attack_source_type#7": 1, "attack_uid#2": 10, "char…
   114.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 6}
   119.2s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 21161, "events#5": [{"frame_id#1": 20625, "seq_in_frame#3": 1, "skill_cast#10": {"character_id#4": 1002, "inst_id#1": 74749964633374433, "skill_id#2"…
   119.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 7}
   124.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 21744, "events#5": [{"frame_id#1": 21496, "seq_in_frame#3": 1, "skill_cast#10": {"character_id#4": 1002, "inst_id#1": 74749964633374433, "skill_id#2"…
   124.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 8}
   129.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 22268, "events#5": [{"add_affix#12": {"affix_atom_ids#3": ["879b0c"], "affix_id#2": 20007, "character_id#4": 42011, "inst_id#1": 4201101}, "frame_id#…
   129.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 9}
   134.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 22820, "events#5": [{"attack_hit#15": {"attack_info_id#3": 1337, "attack_source_id#8": 10025101, "attack_source_type#7": 1, "attack_uid#2": 41, "char…
   134.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 10}
   139.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 23357, "events#5": [{"attack_hit#15": {"attack_info_id#3": 1312, "attack_source_id#8": 10021021, "attack_source_type#7": 1, "attack_uid#2": 49, "char…
   139.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 11}
   144.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 23922, "events#5": [{"attack_hit#15": {"attack_info_id#3": 1338, "attack_source_id#8": 10025101, "attack_source_type#7": 1, "attack_uid#2": 55, "char…
   144.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 12}
   149.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 24478, "events#5": [{"frame_id#1": 24002, "seq_in_frame#3": 1, "skill_cast#10": {"character_id#4": 1002, "inst_id#1": 74749964633374433, "skill_id#2"…
   149.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 13}
   149.4s s2c   20454 SC_Achievement_Complete_Notify         {"achievement_id#1": 40109, "finish_time#3": 1797912254503, "progress#2": 10000}
   149.6s s2c   10744 SC_RedPoint_Update_Notify              {"notify_type#1": 1, "updated_static_red_point_list#2": ["d40f"]}
   154.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 25058, "events#5": [{"frame_id#1": 24770, "seq_in_frame#3": 2, "skill_cast#10": {"character_id#4": 1001, "inst_id#1": 74749964633374434, "skill_id#2"…
   154.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 14}
   159.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 25624, "events#5": [{"attribute_mutations#5": [{"accepted#8": true, "attribute_type#1": 301, "config_index#10": 1, "operation#2": 6, "source_id#5": 7…
   159.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 15}
   164.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 26170, "events#5": [{"deactive_affix#23": {"affix_atom_id#3": 200071, "affix_id#2": 20007, "character_id#4": 42011, "inst_id#1": 4201101}, "frame_id#…
   164.4s c2s   10900 CS_Progress_Event_Trigger              {"args#2": ["3230303034"], "event#1": 161}
   164.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 16}
   164.5s s2c   10912 SC_Unlock_Condition_Update_Ntf         {"unlock_condition_list#1": ["bd85ba0eb1beb90e9d91e0bf01d9d79430addfe0bf01a5b8e0bf0185d2f7348db4e4bf01a9e2b90eeda6debf01f5cddebf01f1d08f13fdf4debf01e5f0e2bf01a5a9e5bf018dddebc6019d82e5bf01ed97e3bf018d…
   164.5s s2c   10901 SC_Progress_Event_Trigger              {"args#3": ["3230303034"]}
   169.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 26947, "events#5": [{"frame_id#1": 26857, "seq_in_frame#3": 1, "summon_spawn#17": {"character_id#2": 1001, "inst_id#1": 74749964633374434, "skill_id#…
   169.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 17}
   174.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 27485, "events#5": [{"attack_hit#15": {"attack_info_id#3": 1622, "attack_source_id#8": 10013001, "attack_source_name#9": "<redacted>", "attack_source…
   174.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 18}
   176.3s c2s   10900 CS_Progress_Event_Trigger              {"args#2": ["3230303033"], "event#1": 161}
   176.5s s2c   10912 SC_Unlock_Condition_Update_Ntf         {"unlock_condition_list#1": ["bd85ba0eb1beb90e9d91e0bf01d9d79430addfe0bf01a5b8e0bf0185d2f7348db4e4bf01a9e2b90eeda6debf01f5cddebf01f1d08f13fdf4debf01e5f0e2bf01a5a9e5bf018dddebc6019d82e5bf01ed97e3bf018d…
   176.5s s2c   10901 SC_Progress_Event_Trigger              {"args#3": ["3230303033"]}
   179.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 28024, "events#5": [{"frame_id#1": 27659, "seq_in_frame#3": 1, "skill_cast#10": {"character_id#4": 1001, "inst_id#1": 74749964633374434, "skill_id#2"…
   179.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 19}
   183.1s c2s   22504 CS_InteractState_Update_REQ            {"interact_state#1": {"inst_id#2": 205001001001, "state#3": 20501, "type#1": 1}}
   183.3s s2c   22505 SC_InteractState_Update_RSP            {"interact_state#2": {"inst_id#2": 205001001001, "state#3": 20501, "type#1": 1}}
   184.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 28541, "events#5": [{"attack_hit#15": {"attack_info_id#3": 1583, "attack_source_id#8": 10011071, "attack_source_type#7": 1, "attack_uid#2": 97, "char…
   184.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 20}
   189.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 29062, "events#5": [{"frame_id#1": 28544, "parry_success#24": {"character_id#2": 1001, "inst_id#1": 74749964633374434}, "seq_in_frame#3": 10, "ts_ms#…
   189.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 21}
   194.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 29590, "events#5": [{"frame_id#1": 29099, "seq_in_frame#3": 2, "skill_cast#10": {"character_id#4": 1001, "inst_id#1": 74749964633374434, "skill_id#2"…
   194.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 22}
   199.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 30080, "events#5": [{"attack_hit#15": {"attack_info_id#3": 1584, "attack_source_id#8": 10011071, "attack_source_type#7": 1, "attack_uid#2": 138, "cha…
   199.4s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 23}
   204.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 30627, "events#5": [{"frame_id#1": 30084, "seq_in_frame#3": 2, "skill_cast#10": {"character_id#4": 1001, "inst_id#1": 74749964633374434, "skill_id#2"…
   204.3s c2s   22504 CS_InteractState_Update_REQ            {"interact_state#1": {"inst_id#2": 205001001001, "state#3": 20501, "type#1": 1}}
   204.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 24}
   204.6s s2c   22505 SC_InteractState_Update_RSP            {"interact_state#2": {"inst_id#2": 205001001001, "state#3": 20501, "type#1": 1}}
   209.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 31147, "events#5": [{"attack_hit#15": {"attack_info_id#3": 1620, "attack_source_id#8": 10014002, "attack_source_name#9": "<redacted>", "attack_source…
   209.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 25}
   214.4s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 31686, "events#5": [{"attack_hit#15": {"attack_info_id#3": 1576, "attack_source_id#8": 10011041, "attack_source_type#7": 1, "attack_uid#2": 184, "cha…
   214.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 26}
   219.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 32231, "events#5": [{"attack_hit#15": {"attack_info_id#3": 1584, "attack_source_id#8": 10011071, "attack_source_type#7": 1, "attack_uid#2": 200, "cha…
   219.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 27}
   224.4s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 32784, "events#5": [{"frame_id#1": 32233, "seq_in_frame#3": 1, "skill_cast#10": {"character_id#4": 1001, "inst_id#1": 74749964633374434, "skill_id#2"…
   224.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 28}
   229.4s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 33288, "events#5": [{"attack_hit#15": {"attack_info_id#3": 1575, "attack_source_id#8": 10011041, "attack_source_type#7": 1, "attack_uid#2": 219, "cha…
   229.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 29}
   234.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 33794, "events#5": [{"attack_hit#15": {"attack_info_id#3": 1620, "attack_source_id#8": 10014002, "attack_source_name#9": "<redacted>", "attack_source…
   234.6s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 30}
   239.3s c2s   22504 CS_InteractState_Update_REQ            {"interact_state#1": {"inst_id#2": 205001001001, "state#3": 20501, "type#1": 1}}
   239.4s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 34433, "events#5": [{"frame_id#1": 33973, "seq_in_frame#3": 2, "skill_cast#10": {"character_id#4": 1002, "inst_id#1": 74749964633374433, "skill_id#2"…
   239.4s s2c   22505 SC_InteractState_Update_RSP            {"interact_state#2": {"inst_id#2": 205001001001, "state#3": 20501, "type#1": 1}}
   239.6s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 31}
   239.6s s2c   20454 SC_Achievement_Complete_Notify         {"achievement_id#1": 40102, "finish_time#3": 1797912344673, "progress#2": 1}
   244.4s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 35065, "events#5": [{"frame_id#1": 34701, "seq_in_frame#3": 2, "summon_spawn#17": {"character_id#2": 1002, "inst_id#1": 74749964633374433, "skill_id#…
   244.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 32}
   249.4s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 35619, "events#5": [{"frame_id#1": 35113, "seq_in_frame#3": 3, "skill_cast#10": {"character_id#4": 1002, "inst_id#1": 74749964633374433, "skill_id#2"…
   249.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 33}
   254.3s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 36184, "events#5": [{"frame_id#1": 35879, "seq_in_frame#3": 1, "skill_cast#10": {"character_id#4": 1002, "inst_id#1": 74749964633374433, "skill_id#2"…
   254.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 34}
   259.4s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 36727, "events#5": [{"frame_id#1": 36196, "seq_in_frame#3": 2, "skill_cast#10": {"character_id#4": 1002, "inst_id#1": 74749964633374433, "skill_id#2"…
   259.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 35}
   264.4s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 37481, "events#5": [{"attack_hit#15": {"attack_info_id#3": 1588, "attack_source_id#8": 10012012, "attack_source_type#7": 1, "attack_uid#2": 325, "cha…
   264.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 36}
   269.4s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 38053, "events#5": [{"frame_id#1": 37631, "seq_in_frame#3": 12, "summon_spawn#17": {"character_id#2": 1001, "inst_id#1": 74749964633374434, "skill_id…
   269.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 37}
   274.4s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 38604, "events#5": [{"frame_id#1": 38058, "seq_in_frame#3": 3, "skill_cast#10": {"character_id#4": 1001, "inst_id#1": 74749964633374434, "skill_id#2"…
   274.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 38}
   279.4s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 39147, "events#5": [{"frame_id#1": 38617, "seq_in_frame#3": 2, "skill_cast#10": {"character_id#4": 1001, "inst_id#1": 74749964633374434, "skill_id#2"…
   279.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 39}
   284.4s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 39703, "events#5": [{"frame_id#1": 39167, "seq_in_frame#3": 2, "skill_cast#10": {"character_id#4": 1002, "inst_id#1": 74749964633374433, "skill_id#2"…
   284.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 40}
   289.4s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 40246, "events#5": [{"frame_id#1": 39714, "seq_in_frame#3": 2, "skill_cast#10": {"character_id#4": 1002, "inst_id#1": 74749964633374433, "skill_id#2"…
   289.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 41}
   294.4s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 40771, "events#5": [{"frame_id#1": 40302, "seq_in_frame#3": 1, "summon_spawn#17": {"character_id#2": 70101, "inst_id#1": 7010101, "skill_id#4": 70101…
   294.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 42}
   299.4s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 41329, "events#5": [{"attack_hit#15": {"attack_info_id#3": 1311, "attack_source_id#8": 10021021, "attack_source_type#7": 1, "attack_uid#2": 517, "cha…
   299.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 43}
   304.4s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 41873, "events#5": [{"frame_id#1": 41331, "seq_in_frame#3": 2, "skill_cast#10": {"character_id#4": 1001, "inst_id#1": 74749964633374434, "skill_id#2"…
   304.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 44}
   309.4s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 42439, "events#5": [{"frame_id#1": 41876, "seq_in_frame#3": 2, "skill_cast#10": {"character_id#4": 1002, "inst_id#1": 74749964633374433, "skill_id#2"…
   309.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 45}
   314.4s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 43021, "events#5": [{"attribute_mutations#5": [{"accepted#8": true, "attribute_type#1": 301, "config_index#10": 1, "operation#2": 6, "source_id#5": 7…
   314.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 46}
   319.4s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 43589, "events#5": [{"attribute_mutations#5": [{"accepted#8": true, "attribute_type#1": 343, "config_index#10": 1, "operation#2": 6, "source_id#5": 8…
   319.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 47}
   321.8s c2s   20902 CS_Leave_Battle                        {"anti_cheat_data#17": [{"hash#2": "f836e815112d02a967abc5c56ee17320bfd9a83e2805604bd4a046f9b53ad72185e6a1872b6e834ca24bf62a48e7426ae16243715b0ba6f7208c08766f824dbb2dfae8fcc1db4832cdc047ca62924eb3", "…
   321.8s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100018600, "progress#3": 1, "task_type#2": 1}
   321.9s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100018801, "progress#3": 1, "task_type#2": 1}
   321.9s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100018800, "progress#3": 1, "task_type#2": 1}
   321.9s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100018901, "progress#3": 1, "task_type#2": 1}
   322.0s s2c   20802 SC_Outside_Attrib_Ntf                  {"data#1": {"attrib_data#2": [{"attrib_type#1": 101, "total_add#4": 10584000, "total_base#2": 43524744}, {"attrib_type#1": 102, "total_add#4": 2334500, "total_base#2": 5082323, "total_multi#3": 4500},…
   322.0s s2c   20802 SC_Outside_Attrib_Ntf                  {"data#1": {"attrib_data#2": [{"attrib_type#1": 101, "total_add#4": 10584000, "total_base#2": 43524744}, {"attrib_type#1": 102, "total_add#4": 2334500, "total_base#2": 5082323, "total_multi#3": 4500},…
   322.0s s2c   20903 SC_Leave_Battle                        {"battle_field_id#4": 1000001, "battle_result#5": 1, "battle_type#3": 4, "battle_uid#2": 74749964632946797}
   322.1s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100018600, "progress#4": 1, "task_type#3": 1}
   322.1s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100018800}, {"action_id#1": 100018801}], "step_id#1": 1000188}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   322.1s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100018801, "progress#4": 1, "task_type#3": 1}
   322.1s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100018900}, {"action_id#1": 100018901}], "step_id#1": 1000189}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   322.1s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100018800, "progress#4": 1, "task_type#3": 1}
   322.1s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100018901, "progress#4": 1, "task_type#3": 1}
   324.4s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 44078, "events#5": [{"attribute_mutations#5": [{"accepted#8": true, "attribute_type#1": 343, "config_index#10": 1, "operation#2": 6, "source_id#5": 8…
   324.5s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 48}
   324.6s c2s   23800 CS_Battle_Log_Report                   {"battle_uid#1": 74749964632946797, "end_frame#4": 44092, "events#5": [{"battle_end#16": {}, "frame_id#1": 44092, "seq_in_frame#3": 1, "ts_ms#2": 1797912429687}], "segment_id#2": 49, "start_frame#3": …
   324.7s s2c   23801 SC_Battle_Log_Report                   {"battle_uid#2": 74749964632946797, "segment_id#3": 49}
   324.7s s2c   20454 SC_Achievement_Complete_Notify         {"achievement_id#1": 40108, "finish_time#3": 1797912429841, "progress#2": 1}
   329.6s c2s   20910 CS_Clear_Battle_Data_Req               {"battle_keys#2": ["01"]}
   329.7s s2c   20911 SC_Clear_Battle_Data_Rsp               
   369.6s c2s   10132 CS_Set_Tmp_Team_Req                    {"team_src#2": {}}
   369.7s s2c   23303 SC_TmpCharacter_Del_Ntf                {"list#1": ["e1fdc787a696e48401"]}
   369.7s s2c   23303 SC_TmpCharacter_Del_Ntf                {"list#1": ["e2fdc787a696e48401"]}
   369.7s s2c   10133 SC_Set_Tmp_Team_Rsp                    {"cur_team#4": {"attrib_data#6": [{"attrib_data#2": [{"attrib_type#1": 101, "total_base#2": 7056000}, {"attrib_type#1": 102, "total_base#2": 428000}, {"attrib_type#1": 103, "total_base#2": 347000}, {"…
   369.7s s2c   20802 SC_Outside_Attrib_Ntf                  {"data#1": {"attrib_data#2": [{"attrib_type#1": 101, "total_base#2": 7056000}, {"attrib_type#1": 102, "total_base#2": 428000}, {"attrib_type#1": 103, "total_base#2": 347000}, {"attrib_type#1": 104, "t…
   370.8s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100018900, "progress#3": 1, "task_type#2": 1}
   370.9s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100018900, "progress#4": 1, "task_type#3": 1}
   370.9s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100019000}], "step_id#1": 1000190}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   371.0s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100019000, "progress#3": 1, "task_type#2": 1}
   371.1s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100019100, "progress#3": 1, "task_type#2": 1}
   371.2s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100019000, "progress#4": 1, "task_type#3": 1}
   371.2s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100019100}], "step_id#1": 1000191}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   371.3s c2s   20000 CS_SavePoint_Unlock                    {"savepoint_id#1": 20500002}
   371.3s c2s   20005 CS_SavePoint_Sync                      {"savepoint_id#1": 20500002}
   371.3s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100019100, "progress#4": 1, "task_type#3": 1}
   371.3s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100019200}], "step_id#1": 1000192}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   371.4s s2c   20001 SC_SavePoint_Unlock                    {"savepoint_id#2": 20500002}
   371.4s s2c   20006 SC_SavePoint_Sync                      {"savepoint_id#2": 20500002}
   379.0s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100019200, "progress#3": 1, "task_type#2": 1}
   379.1s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100019200, "progress#4": 1, "task_type#3": 1}
   379.1s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100019300}], "step_id#1": 1000193}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
   381.4s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100019300, "progress#3": 1, "task_type#2": 1}
   381.5s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100019501, "progress#3": 1, "task_type#2": 1}
   381.5s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100019503, "progress#3": 1, "task_type#2": 1}
   381.5s c2s   10013 CS_Enter_Map                           {"map_id#2": 211001001001, "map_type#3": 0, "next_return_pos#6": 0, "role_id#1": "<redacted>"}
   381.5s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100019504, "progress#3": 1, "task_type#2": 1}
   381.6s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100019300, "progress#4": 1, "task_type#3": 1}
   381.6s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100019500}, {"action_id#1": 100019501}, {"action_id#1": 100019502}, {"action_id#1": 100019503}, {"action_id#1": 100019504}], "step_…
   381.7s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100019501, "progress#4": 1, "task_type#3": 1}
   381.7s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 100019503, "progress#4": 1, "task_type#3": 1}
   381.7s s2c   10014 SC_Enter_Map                           {"map_id#3": 211001001001, "map_info#5": {"current_gametime#1": 325, "current_weather#2": 2}, "role_id#2": "<redacted>"}
   381.7s s2c   10017 SC_Map_Ready_Ntf                       {"current_savepoint#4": 20500002, "last_logout_location#3": {"x#1": 1770, "y#2": -109927, "z#3": -9825}, "map_id#1": 211001001001, "unlocked_savepoints#6": ["a49ce309a19ce309a29ce309"]}
   384.7s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100019500, "progress#3": 1, "task_type#2": 1}
   412.4s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 100019502, "progress#3": 1, "task_type#2": 1}
   417.0s c2s   10015 CS_Fin_Enter_Map                       {"map_id#2": 211001001001, "map_type#3": 0, "role_id#1": "<redacted>"}
   417.1s s2c   10016 SC_Fin_Enter_Map                       {"current_savepoint#7": 20500002, "last_logout_location#6": {"x#1": 1770, "y#2": -109927, "z#3": -9825}, "map_id#3": 211001001001, "role_id#2": "<redacted>", "role_info#4": {"base_info#1": {"gender#4"…
   417.3s s2c   10744 SC_RedPoint_Update_Notify              {"notify_type#1": 1, "updated_dynamic_red_point_list#3": [{"bussiness_ids#2": ["0302"], "red_point_id#1": 28001}, {"bussiness_ids#2": ["f955"], "red_point_id#1": 7001}, {"bussiness_ids#2": ["ebd3ab058…
   419.4s c2s   20800 CS_Outside_Attrib_Query                
   419.4s c2s   10210 CS_Item_Bag_Get_List                   
   419.4s c2s   23300 CS_TmpCharacter_List_Req               
   419.4s c2s   10120 CS_Character_Teams                     
   419.4s c2s   10300 CS_Task_List                           
   419.4s c2s   10320 CS_Task_Track_Data_Req                 
   419.4s c2s   21500 CS_Patrol_Monster_Req                  
   419.4s c2s   10600 CS_Buff_Sync                           
   419.4s c2s   24520 CS_DisableFunctionList                 
   419.4s c2s   21200 CS_Req_Region_Progress                 
   419.4s c2s   22502 CS_InteractState_All_Data_REQ          
   419.4s c2s   23900 CS_Profile_Full_Data_Req               
   419.5s s2c   10911 SC_Unlock_Data_Get                     {"unlock_condition_list#2": ["bd85ba0ef5df8e31b1beb90e9d91e0bf01d9d79430addfe0bf01a5b8e0bf0185d2f7348db4e4bf01a9e2b90eeda6debf01f5cddebf01f1d08f13fdf4debf01e5f0e2bf01a5a9e5bf018dddebc6019d82e5bf01ed97…
   419.5s s2c   10741 SC_RedPoint_List                       {"dynamic_red_point_list#3": [{"bussiness_ids#2": ["e199cc0a"], "red_point_id#1": 29105}, {"bussiness_ids#2": ["81b6cd0a"], "red_point_id#1": 29109}, {"bussiness_ids#2": ["8c8d06f955"], "red_point_id#…
   419.5s s2c   20801 SC_Outside_Attrib_Query                {"data#2": [{"attrib_data#2": [{"attrib_type#1": 101, "total_base#2": 7056000}, {"attrib_type#1": 102, "total_base#2": 428000}, {"attrib_type#1": 103, "total_base#2": 347000}, {"attrib_type#1": 104, "…
   419.5s s2c   10102 SC_Character_List_Rsp                  {"list#2": [{"character_id#2": 1002, "inst_id#1": 74793945098232184, "level#3": 1}]}
   419.5s s2c   10211 SC_Item_Bag_Get_List                   {"items#1": [{"item_id#1": 11201003, "item_num#2": 5}, {"item_id#1": 12240001, "item_num#2": 5}]}
   419.5s s2c   10501 SC_Talent_Query                        {"infos#2": [{"inst_id#1": 74793945098232184}]}
   419.5s s2c   23301 SC_TmpCharacter_List_Rsp               
   419.5s s2c   10121 SC_Character_Teams                     {"cur_team#3": {"attrib_data#6": [{"attrib_data#2": [{"attrib_type#1": 101, "total_base#2": 7056000}, {"attrib_type#1": 102, "total_base#2": 428000}, {"attrib_type#1": 103, "total_base#2": 347000}, {"…
   419.5s s2c   10301 SC_Task_List                           {"task_data#4": {"finished_tasks#3": [{"task_id#1": 10001, "task_type#2": 1}], "processing_tasks#2": [{"current_step#3": {"actions#2": [{"action_id#1": 90060100}], "step_id#1": 900601}, "is_activated#…
   419.5s s2c   10321 SC_Task_Track_Data_Rsp                 {"tracked#1": [{"task#2": {"task_id#1": 10001, "task_type#2": 1}, "world_map_id#1": 205}]}
   419.5s s2c   21501 SC_Patrol_Monster_Res                  
   419.5s s2c   10205 SC_PlayerAttr_Update_Ntf               {"update_attrs#1": [{"attr_type#1": 2, "value_uint32#3": 0}]}
   419.6s s2c   10601 SC_Buff_Sync                           
   419.6s s2c   10701 SC_Case_Data                           
   419.6s s2c   24521 SC_DisableFunctionList                 {"system_id_list#2": ["9e03"]}
   419.6s s2c   21201 SC_Res_Region_Progress                 
   419.6s s2c   22503 SC_InteractState_All_Data_RSP          {"interact_states#1": [{"inst_id#2": 205001001001, "state#3": 20501, "type#1": 1}]}
   419.6s s2c   10314 SC_Task_Accept_Info_Rsp                {"task_accept_infos#2": [{"task_id#1": 80728, "task_type#2": 1}]}
   419.6s s2c   23901 SC_Profile_Full_Data_Rsp               {"profile_data#2": {"achievement_low_count#17": 4, "character_unlock_count#13": 1, "decoration_id#8": 22240001, "gender#22": 1, "head_frame_id#6": 22220001, "head_icon_id#5": 22210012, "intel_center_l…
   420.1s c2s   20450 CS_Achievement_Query                   
   420.1s c2s   24460 CS_Npc_Pos_Req                         {"map_ids#1": ["a9888f859206"]}
   420.2s c2s   23802 CS_Battle_Verify_Switch_Query_Req      
   420.2s s2c   20451 SC_Achievement_Query                   {"data#2": {"achievement_group_list#2": [{"achievement_group_id#1": 503}, {"achievement_group_id#1": 502}, {"achievement_group_id#1": 501}, {"achievement_group_id#1": 403}, {"achievement_group_id#1": …
   420.4s s2c   24461 SC_Npc_Pos_Res                         {"npcs#2": [{"id#1": 1010001, "pos#2": {"x#1": 16532291, "y#2": 3213783, "z#3": 3212119}, "rot#3": {"y#2": -975}}]}
   420.4s s2c   23803 SC_Battle_Verify_Switch_Query_Rsp      {"report_enabled#1": true}
   421.1s c2s   10322 CS_Task_Track_Req                      {"task#1": {"task_id#1": 11001, "task_type#2": 1}, "world_map_id#2": 211}
   421.2s c2s   10600 CS_Buff_Sync                           
   421.3s s2c   10323 SC_Task_Track_Rsp                      {"task#2": {"task_id#1": 11001, "task_type#2": 1}, "world_map_id#3": 211}
   421.3s s2c   10601 SC_Buff_Sync                           
   421.7s c2s   20000 CS_SavePoint_Unlock                    {"savepoint_id#1": 1010001}
   421.8s s2c   20001 SC_SavePoint_Unlock                    {"savepoint_id#2": 1010001}
   422.2s c2s   20005 CS_SavePoint_Sync                      {"savepoint_id#1": 1010001}
   422.3s s2c   20006 SC_SavePoint_Sync                      {"savepoint_id#2": 1010001}
   443.7s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 110014000, "progress#3": 1, "task_type#2": 1}
   443.8s c2s   10303 CS_Task_ActionUpdate                   {"action_id#1": 1100140000, "progress#3": 1, "task_type#2": 1}
   443.9s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 110014000, "progress#4": 1, "task_type#3": 1}
   443.9s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 1100140000}], "step_id#1": 11001400}, "is_activated#4": true, "task_id#1": 11001, "task_type#2": 1}}
   443.9s s2c   10913 SC_Unlock_Feature_Update_Ntf           {"unlock_feature_list#1": [{"feature_id#1": 43}, {"feature_id#1": 36}, {"feature_id#1": 33}, {"feature_id#1": 31}, {"feature_id#1": 27}, {"feature_id#1": 19}, {"feature_id#1": 18}, {"feature_id#1": 10…
   443.9s s2c   10913 SC_Unlock_Feature_Update_Ntf           {"unlock_feature_list#1": [{"feature_id#1": 43}, {"feature_id#1": 36}, {"feature_id#1": 33}, {"feature_id#1": 31}, {"feature_id#1": 27}, {"feature_id#1": 19}, {"feature_id#1": 18}, {"feature_id#1": 10…
   443.9s s2c   10912 SC_Unlock_Condition_Update_Ntf         {"unlock_condition_list#1": ["f5bee3bf018dc3dfbf0195eadfbf01858de4bf0195dbe4bf01859cdfbf01ed97e3bf019d82e5bf018dddebc601a5a9e5bf01e5f0e2bf01fdf4debf01f1d08f13f5cddebf018de3b90eeda6debf01a9e2b90e8db4e4…
   443.9s s2c   10744 SC_RedPoint_Update_Notify              {"notify_type#1": 1, "updated_dynamic_red_point_list#3": [{"bussiness_ids#2": ["b19fed0e"], "red_point_id#1": 15001}]}
   444.0s s2c   10304 SC_Task_ActionUpdate                   {"action_id#2": 1100140000, "progress#4": 1, "task_type#3": 1}
   444.0s s2c   10302 SC_Task_ProgressUpdate_Ntf             {"updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 110010500}], "step_id#1": 1100105}, "is_activated#4": true, "task_id#1": 11001, "task_type#2": 1}}
   460.4s c2s   23930 CS_Player_Level_Reward_Data_Req        
   460.5s s2c   23931 SC_Player_Level_Reward_Data_Rsp        {"nodes#2": [{"level#1": 1, "state#3": 2}, {"level#1": 2, "state#3": 2}, {"level#1": 3, "state#3": 2}, {"level#1": 4, "state#3": 1}, {"level#1": 5, "state#3": 1}, {"level#1": 6, "state#3": 1}, {"level…
   462.8s c2s   23932 CS_Player_Level_Reward_Claim_Req       
   462.9s s2c   10404 SC_Money_Update                        {"amount#3": 44000, "type#2": 1}
   462.9s s2c   10404 SC_Money_Update                        {"amount#3": 46000, "type#2": 1}
   462.9s s2c   10404 SC_Money_Update                        {"amount#3": 48000, "type#2": 1}
   462.9s s2c   10212 SC_Item_Bag_Change_Ntf                 {"items#2": [{"is_new#3": true, "item_id#1": 11201002, "item_num#2": 2}, {"is_new#3": true, "item_id#1": 12230001, "item_num#2": 2}, {"is_new#3": true, "item_id#1": 21900001, "item_num#2": 1}], "reaso…
   462.9s s2c   10217 SC_Award_Show_Ntf                      {"items#1": [{"is_new#3": true, "item_count#2": 2, "item_id#1": 11201002}, {"item_count#2": 2000, "item_id#1": 1}, {"is_new#3": true, "item_count#2": 2, "item_id#1": 12230001}, {"item_count#2": 2000, …
   462.9s s2c   10744 SC_RedPoint_Update_Notify              {"notify_type#1": 1, "updated_dynamic_red_point_list#3": [{"bussiness_ids#2": ["ead3ab05f1baea05e1d5b80a"], "red_point_id#1": 3004}]}
   462.9s s2c   23933 SC_Player_Level_Reward_Claim_Rsp       {"claimed_levels#2": ["010203"]}
   463.0s s2c   10744 SC_RedPoint_Update_Notify              {"notify_type#1": 2, "updated_dynamic_red_point_list#3": [{"bussiness_ids#2": ["010203"], "red_point_id#1": 28001}]}
   470.3s c2s   20450 CS_Achievement_Query                   
   470.4s s2c   20451 SC_Achievement_Query                   {"data#2": {"achievement_group_list#2": [{"achievement_group_id#1": 503}, {"achievement_group_id#1": 502}, {"achievement_group_id#1": 501}, {"achievement_group_id#1": 403}, {"achievement_group_id#1": …
   478.4s c2s   20452 CS_Achievement_Claim_Reward            {"all_achievement_ids#1": ["a6b902"]}
   478.5s s2c   10404 SC_Money_Update                        {"amount#3": 57, "type#2": 3}
   478.5s s2c   10217 SC_Award_Show_Ntf                      {"items#1": [{"item_count#2": 5, "item_id#1": 770002}], "source#3": 16, "type#2": 1}
   478.5s s2c   20453 SC_Achievement_Claim_Reward            {"all_achievement_ids#2": ["a6b902"]}
   480.3s c2s   20452 CS_Achievement_Claim_Reward            {"all_achievement_ids#1": ["acb902"]}
   480.4s s2c   10404 SC_Money_Update                        {"amount#3": 62, "type#2": 3}
   480.4s s2c   10217 SC_Award_Show_Ntf                      {"items#1": [{"item_count#2": 5, "item_id#1": 770002}], "source#3": 16, "type#2": 1}
   480.4s s2c   20453 SC_Achievement_Claim_Reward            {"all_achievement_ids#2": ["acb902"]}
   482.7s c2s   20452 CS_Achievement_Claim_Reward            {"all_achievement_ids#1": ["adb902"]}
   482.9s s2c   10404 SC_Money_Update                        {"amount#3": 67, "type#2": 3}
   482.9s s2c   10217 SC_Award_Show_Ntf                      {"items#1": [{"item_count#2": 5, "item_id#1": 770002}], "source#3": 16, "type#2": 1}
   482.9s s2c   20453 SC_Achievement_Claim_Reward            {"all_achievement_ids#2": ["adb902"]}
   485.2s c2s   20452 CS_Achievement_Claim_Reward            {"all_achievement_ids#1": ["f54e"]}
   485.4s s2c   10404 SC_Money_Update                        {"amount#3": 72, "type#2": 3}
   485.4s s2c   10217 SC_Award_Show_Ntf                      {"items#1": [{"item_count#2": 5, "item_id#1": 770002}], "source#3": 16, "type#2": 1}
   485.4s s2c   20453 SC_Achievement_Claim_Reward            {"all_achievement_ids#2": ["f54e"]}
   485.6s s2c   10744 SC_RedPoint_Update_Notify              {"notify_type#1": 2, "updated_static_red_point_list#2": ["d40f"]}
   493.8s c2s   23902 CS_Profile_Query_Req                   {"uid_list#1": ["9af0d1c80d"]}
   494.0s s2c   23903 SC_Profile_Query_Rsp                   {"query_result_list#2": [{"profile_data#2": {"achievement_low_count#17": 4, "character_unlock_count#13": 1, "decoration_id#8": 22240001, "gender#22": 1, "head_frame_id#6": 22220001, "head_icon_id#5": …
   499.3s c2s   23902 CS_Profile_Query_Req                   {"uid_list#1": ["9af0d1c80d"]}
   499.5s s2c   23903 SC_Profile_Query_Rsp                   {"query_result_list#2": [{"profile_data#2": {"achievement_low_count#17": 4, "character_unlock_count#13": 1, "decoration_id#8": 22240001, "gender#22": 1, "head_frame_id#6": 22220001, "head_icon_id#5": …
```

## Payload reference

One representative payload per state-changing server message, taken from
its first appearance.

### 10002 `SC_Account_Login`

first seen at 0.8s, 1 times

```json
{"brief_role#6": {"role_id#1": "<redacted>"}, "connect_identify_id#2": "<redacted>", "env#12": "50642d52656c656173652d41534941", "notify_id#11": "70726f645f6f6666696369616c5f61736961", "userid#8": "<redacted>", "world_id#3": 976}
```

### 10008 `SC_Role_Login`

first seen at 1.5s, 1 times

```json
{"current_savepoint#7": 20500001, "is_inited_name#9": true, "login_id#11": "<redacted>", "map_id#5": 205001001001, "time_zone_offset_seconds#10": 28800}
```

### 10014 `SC_Enter_Map`

first seen at 2.2s, 2 times

```json
{"map_id#3": 205001001001, "map_info#5": {"current_gametime#1": 17, "current_weather#2": 2}, "role_id#2": "<redacted>"}
```

### 10017 `SC_Map_Ready_Ntf`

first seen at 2.2s, 2 times

```json
{"current_savepoint#4": 20500001, "last_logout_location#3": {"x#1": -8543, "y#2": -1409, "z#3": 1705}, "map_id#1": 205001001001, "unlocked_savepoints#6": ["a49ce309a19ce309"]}
```

### 10302 `SC_Task_ProgressUpdate_Ntf`

first seen at 3.3s, 14 times

```json
{"updateType#2": 3, "updated_data#1": {"current_step#3": {"actions#2": [{"action_id#1": 100017700}, {"action_id#1": 100017701}, {"action_id#1": 100017702}, {"action_id#1": 100017703}, {"action_id#1": 100017704}, {"action_id#1": 100017705}], "step_id#1": 1000177}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}}
```

### 10016 `SC_Fin_Enter_Map`

first seen at 3.3s, 2 times

```json
{"current_savepoint#7": 20500001, "last_logout_location#6": {"x#1": -8543, "y#2": -1409, "z#3": 1705}, "map_id#3": 205001001001, "role_id#2": "<redacted>", "role_info#4": {"base_info#1": {"gender#4": 1, "level_data#10": {"team_level#3": 1, "world_level_cur#2": 1, "world_level_max#1": 1}, "money#11": [{"amount#2": 2000, "type#1": 1}, {"amount#2": 2, "type#1": 3}, {"amount#2": 15000, "type#1": 6}], "name_code#13": "<redacted>", "player_attr#5": [{"attr_type#1": 2, "value_uint32#3": 21}, {"attr_type#1": 3, "value_uint32#3": 240}, {"attr_type#1": 4, "value_int64#4": 0}], "role_id#1": "<redacted>", "role_name#2": "<redacted>", "role_name_inited#6": true, "second_role_name#12": "<redacted>"}, "glo…
```

### 10301 `SC_Task_List`

first seen at 5.5s, 2 times

```json
{"task_data#4": {"processing_tasks#2": [{"current_step#3": {"actions#2": [{"action_id#1": 100017700}, {"action_id#1": 100017701}, {"action_id#1": 100017702}, {"action_id#1": 100017703}, {"action_id#1": 100017704}, {"action_id#1": 100017705}], "step_id#1": 1000177}, "is_activated#4": true, "task_id#1": 10001, "task_type#2": 1}, {"current_step#3": {"actions#2": [{"action_id#1": 999800100}], "step_id#1": 9998001}, "is_activated#4": true, "task_id#1": 99980, "task_type#2": 1}, {"current_step#3": {"actions#2": [{"action_id#1": 10010100}], "step_id#1": 100101}, "is_activated#4": true, "task_id#1": 1001, "task_type#2": 2}, {"current_step#3": {"actions#2": [{"action_id#1": 90060100}], "step_id#1": 9…
```

### 10741 `SC_RedPoint_List`

first seen at 5.5s, 2 times

```json
{"dynamic_red_point_list#3": [{"bussiness_ids#2": ["e199cc0a"], "red_point_id#1": 29105}, {"bussiness_ids#2": ["81b6cd0a"], "red_point_id#1": 29109}, {"bussiness_ids#2": ["8c8d06"], "red_point_id#1": 7001}, {"bussiness_ids#2": ["a990ec5f"], "red_point_id#1": 5001}, {"bussiness_ids#2": ["01"], "red_point_id#1": 28001}, {"bussiness_ids#2": ["01"], "red_point_id#1": 27301}, {"bussiness_ids#2": ["fe07fb07e9078708ea07eb07f207f307"], "red_point_id#1": 19002}, {"bussiness_ids#2": ["cd53b154b254"], "red_point_id#1": 19101}, {"bussiness_ids#2": ["0703"], "red_point_id#1": 60002}, {"bussiness_ids#2": ["fb07e907"], "red_point_id#1": 19001}, {"bussiness_ids#2": ["dccbcb0ad1cbcb0a"], "red_point_id#1": 29…
```

### 10321 `SC_Task_Track_Data_Rsp`

first seen at 5.5s, 2 times

```json
{"tracked#1": [{"task#2": {"task_id#1": 10001, "task_type#2": 1}, "world_map_id#1": 205}]}
```

### 10911 `SC_Unlock_Data_Get`

first seen at 5.5s, 2 times

```json
{"unlock_condition_list#2": ["bd85ba0eb1beb90e9d91e0bf01d9d79430addfe0bf01a5b8e0bf0185d2f7348db4e4bf01eda6debf01f5cddebf01f1d08f13fdf4debf01e5f0e2bf01a5a9e5bf018dddebc6019d82e5bf01ed97e3bf018d91ec5fc9e42a859cdfbf0195dbe4bf01858de4bf01fde5e3bf0195eadfbf018dc3dfbf01f5bee3bf01"], "unlock_feature_list#3": [{"feature_id#1": 43}, {"feature_id#1": 36}, {"feature_id#1": 33}, {"feature_id#1": 31}, {"feature_id#1": 19}, {"feature_id#1": 18}, {"feature_id#1": 1003}, {"feature_id#1": 1002}, {"feature_id#1": 56}, {"feature_id#1": 1001}, {"feature_id#1": 1005}, {"feature_id#1": 1006}, {"feature_id#1": 63}, {"feature_id#1": 1007}, {"feature_id#1": 1008}, {"feature_id#1": 1009}, {"feature_id#1": 78}, {"feat…
```

### 20801 `SC_Outside_Attrib_Query`

first seen at 5.5s, 2 times

```json
{"data#2": [{"attrib_data#2": [{"attrib_type#1": 101, "total_base#2": 7056000}, {"attrib_type#1": 102, "total_base#2": 428000}, {"attrib_type#1": 103, "total_base#2": 347000}, {"attrib_type#1": 104, "total_base#2": 500}, {"attrib_type#1": 105, "total_base#2": 5000}, {"attrib_type#1": 113, "total_base#2": 10000}, {"attrib_type#1": 1164, "total_base#2": 1000000}, {"attrib_type#1": 1149, "total_base#2": 10000}, {"attrib_type#1": 1204, "total_base#2": 500}, {"attrib_type#1": 1205, "total_base#2": 5000}, {"attrib_type#1": 1001, "total_base#2": 7056000}, {"attrib_type#1": 1150}], "inst_id#1": 74793945098232184}]}
```

### 10102 `SC_Character_List_Rsp`

first seen at 5.5s, 2 times

```json
{"list#2": [{"character_id#2": 1002, "inst_id#1": 74793945098232184, "level#3": 1}]}
```

### 10211 `SC_Item_Bag_Get_List`

first seen at 5.5s, 2 times

```json

```

### 10501 `SC_Talent_Query`

first seen at 5.5s, 2 times

```json
{"infos#2": [{"inst_id#1": 74793945098232184}]}
```

### 23301 `SC_TmpCharacter_List_Rsp`

first seen at 5.5s, 2 times

```json

```

### 10121 `SC_Character_Teams`

first seen at 5.5s, 2 times

```json
{"cur_team#3": {"attrib_data#6": [{"attrib_data#2": [{"attrib_type#1": 101, "total_base#2": 7056000}, {"attrib_type#1": 102, "total_base#2": 428000}, {"attrib_type#1": 103, "total_base#2": 347000}, {"attrib_type#1": 104, "total_base#2": 500}, {"attrib_type#1": 105, "total_base#2": 5000}, {"attrib_type#1": 113, "total_base#2": 10000}, {"attrib_type#1": 1164, "total_base#2": 1000000}, {"attrib_type#1": 1149, "total_base#2": 10000}, {"attrib_type#1": 1204, "total_base#2": 500}, {"attrib_type#1": 1205, "total_base#2": 5000}, {"attrib_type#1": 1001, "total_base#2": 7056000}, {"attrib_type#1": 1150}], "inst_id#1": 74793945098232184}], "character_temporary_liquid#7": [{"chara_uid#1": 74793945098232…
```

### 21501 `SC_Patrol_Monster_Res`

first seen at 5.5s, 2 times

```json

```

### 10601 `SC_Buff_Sync`

first seen at 5.5s, 4 times

```json

```

### 24521 `SC_DisableFunctionList`

first seen at 5.5s, 2 times

```json
{"system_id_list#2": ["9e03"]}
```

### 10701 `SC_Case_Data`

first seen at 5.5s, 2 times

```json

```

### 21201 `SC_Res_Region_Progress`

first seen at 5.5s, 2 times

```json

```

### 22503 `SC_InteractState_All_Data_RSP`

first seen at 5.5s, 2 times

```json
{"interact_states#1": [{"inst_id#2": 205001001001, "state#3": 20501, "type#1": 1}]}
```

### 10205 `SC_PlayerAttr_Update_Ntf`

first seen at 5.5s, 2 times

```json
{"update_attrs#1": [{"attr_type#1": 2, "value_uint32#3": 1}]}
```

### 10323 `SC_Task_Track_Rsp`

first seen at 7.0s, 2 times

```json
{"task#2": {"task_id#1": 10001, "task_type#2": 1}, "world_map_id#3": 205}
```

### 20451 `SC_Achievement_Query`

first seen at 7.2s, 3 times

```json
{"data#2": {"achievement_group_list#2": [{"achievement_group_id#1": 503}, {"achievement_group_id#1": 502}, {"achievement_group_id#1": 501}, {"achievement_group_id#1": 403}, {"achievement_group_id#1": 402}, {"achievement_group_id#1": 401}, {"achievement_group_id#1": 304}, {"achievement_group_id#1": 101}, {"achievement_group_id#1": 205}, {"achievement_group_id#1": 102}, {"achievement_group_id#1": 206}, {"achievement_group_id#1": 103}, {"achievement_group_id#1": 104}, {"achievement_group_id#1": 201}, {"achievement_group_id#1": 202}, {"achievement_group_id#1": 203}, {"achievement_group_id#1": 204}, {"achievement_group_id#1": 504}, {"achievement_group_id#1": 301}, {"achievement_group_id#1": 302},…
```

### 24461 `SC_Npc_Pos_Res`

first seen at 7.2s, 2 times

```json
{"npcs#2": [{"id#1": 20500004, "pos#2": {"x#1": -2012, "y#2": -1647, "z#3": 4276}, "rot#3": {}}, {"id#1": 20500001, "pos#2": {"x#1": -591000, "y#2": 1000, "z#3": -6000}, "rot#3": {}}, {"id#1": 20500002, "pos#2": {"x#1": -193722, "y#2": -10992522, "z#3": -997285}, "rot#3": {}}, {"id#1": 20500003, "pos#2": {"x#1": -36600, "y#2": 7650, "z#3": -2149200}, "rot#3": {"y#2": -9000}}, {"id#1": 971305012, "pos#2": {"x#1": -336169, "y#2": -37067, "z#3": 102686}, "rot#3": {"y#2": 18000}}]}
```

### 23803 `SC_Battle_Verify_Switch_Query_Rsp`

first seen at 7.2s, 2 times

```json
{"report_enabled#1": true}
```

### 10304 `SC_Task_ActionUpdate`

first seen at 10.1s, 24 times

```json
{"action_id#2": 100017700, "progress#4": 1, "task_type#3": 1}
```

### 20901 `SC_Enter_Battle`

first seen at 10.3s, 1 times

```json
{"battle_field_id#4": 1000001, "battle_type#3": 4, "battle_uid#2": 74749964632946797, "random_seed#5": 1642260703}
```

### 23302 `SC_TmpCharacter_Add_Ntf`

first seen at 10.4s, 3 times

```json
{"list#1": [{"attrib_data#4": [{"attrib_type#1": 101, "total_add#4": 3528000, "total_base#2": 19568976}, {"attrib_type#1": 102, "total_add#4": 805500, "total_base#2": 2324405, "total_multi#3": 3230}, {"attrib_type#1": 103, "total_add#4": 248000, "total_base#2": 1335950}, {"attrib_type#1": 104, "total_base#2": 500}, {"attrib_type#1": 105, "total_base#2": 5300}, {"attrib_type#1": 113, "total_base#2": 10000}, {"attrib_type#1": 1164, "total_base#2": 1000000}, {"attrib_type#1": 1149, "total_base#2": 10000}, {"attrib_type#1": 1204, "total_base#2": 500}, {"attrib_type#1": 1205, "total_base#2": 5000}, {"attrib_type#1": 317, "total_base#2": 610}, {"attrib_type#1": 1001, "total_base#2": 23096976}, {"a…
```

### 10133 `SC_Set_Tmp_Team_Rsp`

first seen at 10.4s, 3 times

```json
{"cur_team#4": {"attrib_data#6": [{"attrib_data#2": [{"attrib_type#1": 101, "total_add#4": 3528000, "total_base#2": 19568976}, {"attrib_type#1": 102, "total_add#4": 805500, "total_base#2": 2324405, "total_multi#3": 3230}, {"attrib_type#1": 103, "total_add#4": 248000, "total_base#2": 1335950}, {"attrib_type#1": 104, "total_base#2": 500}, {"attrib_type#1": 105, "total_base#2": 5300}, {"attrib_type#1": 113, "total_base#2": 10000}, {"attrib_type#1": 1164, "total_base#2": 1000000}, {"attrib_type#1": 1149, "total_base#2": 10000}, {"attrib_type#1": 1204, "total_base#2": 500}, {"attrib_type#1": 1205, "total_base#2": 5000}, {"attrib_type#1": 317, "total_base#2": 610}, {"attrib_type#1": 1001, "total_b…
```

### 20802 `SC_Outside_Attrib_Ntf`

first seen at 10.4s, 8 times

```json
{"data#1": {"attrib_data#2": [{"attrib_type#1": 101, "total_add#4": 3528000, "total_base#2": 19568976}, {"attrib_type#1": 102, "total_add#4": 805500, "total_base#2": 2324405, "total_multi#3": 3230}, {"attrib_type#1": 103, "total_add#4": 248000, "total_base#2": 1335950}, {"attrib_type#1": 104, "total_base#2": 500}, {"attrib_type#1": 105, "total_base#2": 5300}, {"attrib_type#1": 113, "total_base#2": 10000}, {"attrib_type#1": 1164, "total_base#2": 1000000}, {"attrib_type#1": 1149, "total_base#2": 10000}, {"attrib_type#1": 1204, "total_base#2": 500}, {"attrib_type#1": 1205, "total_base#2": 5000}, {"attrib_type#1": 317, "total_base#2": 610}, {"attrib_type#1": 1001, "total_base#2": 23096976}, {"at…
```

### 20907 `SC_Start_Battle`

first seen at 10.5s, 1 times

```json
{"battle_field_id#4": 1000001, "battle_type#3": 4, "battle_uid#2": 74749964632946797}
```

### 20006 `SC_SavePoint_Sync`

first seen at 10.7s, 3 times

```json
{"savepoint_id#2": 20500001}
```

### 23303 `SC_TmpCharacter_Del_Ntf`

first seen at 11.7s, 3 times

```json
{"list#1": ["defdc787a696e48401"]}
```

### 22505 `SC_InteractState_Update_RSP`

first seen at 89.4s, 4 times

```json
{"interact_state#2": {"inst_id#2": 205001001001, "state#3": 20501, "type#1": 1}}
```

### 23801 `SC_Battle_Log_Report`

first seen at 89.4s, 49 times

```json
{"battle_uid#2": 74749964632946797, "segment_id#3": 1}
```

### 20454 `SC_Achievement_Complete_Notify`

first seen at 149.4s, 3 times

```json
{"achievement_id#1": 40109, "finish_time#3": 1797912254503, "progress#2": 10000}
```

### 10744 `SC_RedPoint_Update_Notify`

first seen at 149.6s, 6 times

```json
{"notify_type#1": 1, "updated_static_red_point_list#2": ["d40f"]}
```

### 10912 `SC_Unlock_Condition_Update_Ntf`

first seen at 164.5s, 3 times

```json
{"unlock_condition_list#1": ["bd85ba0eb1beb90e9d91e0bf01d9d79430addfe0bf01a5b8e0bf0185d2f7348db4e4bf01a9e2b90eeda6debf01f5cddebf01f1d08f13fdf4debf01e5f0e2bf01a5a9e5bf018dddebc6019d82e5bf01ed97e3bf018d91ec5fc9e42a859cdfbf0195dbe4bf01858de4bf01fde5e3bf0195eadfbf018dc3dfbf01f5bee3bf01"]}
```

### 10901 `SC_Progress_Event_Trigger`

first seen at 164.5s, 2 times

```json
{"args#3": ["3230303034"]}
```

### 20903 `SC_Leave_Battle`

first seen at 322.0s, 1 times

```json
{"battle_field_id#4": 1000001, "battle_result#5": 1, "battle_type#3": 4, "battle_uid#2": 74749964632946797}
```

### 20911 `SC_Clear_Battle_Data_Rsp`

first seen at 329.7s, 1 times

```json

```

### 20001 `SC_SavePoint_Unlock`

first seen at 371.4s, 2 times

```json
{"savepoint_id#2": 20500002}
```

### 10314 `SC_Task_Accept_Info_Rsp`

first seen at 419.6s, 1 times

```json
{"task_accept_infos#2": [{"task_id#1": 80728, "task_type#2": 1}]}
```

### 23901 `SC_Profile_Full_Data_Rsp`

first seen at 419.6s, 1 times

```json
{"profile_data#2": {"achievement_low_count#17": 4, "character_unlock_count#13": 1, "decoration_id#8": 22240001, "gender#22": 1, "head_frame_id#6": 22220001, "head_icon_id#5": 22210012, "intel_center_level#15": 1, "level#4": 3, "name#2": "<redacted>", "name_code#3": "<redacted>", "platform_data#20": {"channel_name#2": "<redacted>", "channel_uid#3": "<redacted>", "plat_id#1": 3}, "realty_level#16": 1, "uid#1": <recorded-session-role-id>, "world_level#12": 1}, "unlocked_decoration_list#7": ["81b6cd0a"], "unlocked_head_frame_list#5": ["e199cc0a"], "unlocked_head_icon_list#4": ["dccbcb0ad1cbcb0a"]}
```

### 10913 `SC_Unlock_Feature_Update_Ntf`

first seen at 443.9s, 2 times

```json
{"unlock_feature_list#1": [{"feature_id#1": 43}, {"feature_id#1": 36}, {"feature_id#1": 33}, {"feature_id#1": 31}, {"feature_id#1": 27}, {"feature_id#1": 19}, {"feature_id#1": 18}, {"feature_id#1": 1003}, {"feature_id#1": 1002}, {"feature_id#1": 56}, {"feature_id#1": 1001}, {"feature_id#1": 1005}, {"feature_id#1": 1006}, {"feature_id#1": 63}, {"feature_id#1": 1007}, {"feature_id#1": 1008}, {"feature_id#1": 1009}, {"feature_id#1": 78}, {"feature_id#1": 13}, {"feature_id#1": 71}, {"feature_id#1": 1012}, {"feature_id#1": 67}, {"feature_id#1": 1011}, {"feature_id#1": 1010}]}
```

### 23931 `SC_Player_Level_Reward_Data_Rsp`

first seen at 460.5s, 1 times

```json
{"nodes#2": [{"level#1": 1, "state#3": 2}, {"level#1": 2, "state#3": 2}, {"level#1": 3, "state#3": 2}, {"level#1": 4, "state#3": 1}, {"level#1": 5, "state#3": 1}, {"level#1": 6, "state#3": 1}, {"level#1": 7, "state#3": 1}, {"level#1": 8, "state#3": 1}, {"level#1": 9, "state#3": 1}, {"level#1": 10, "state#3": 1}, {"level#1": 11, "state#3": 1}, {"level#1": 12, "state#3": 1}, {"level#1": 13, "state#3": 1}, {"level#1": 14, "state#3": 1}, {"level#1": 15, "state#3": 1}, {"level#1": 16, "state#3": 1}, {"level#1": 17, "state#3": 1}, {"level#1": 18, "state#3": 1}, {"level#1": 19, "state#3": 1}, {"is_milestone#2": true, "level#1": 20, "state#3": 1}, {"level#1": 21, "state#3": 1}, {"level#1": 22, "stat…
```

### 10404 `SC_Money_Update`

first seen at 462.9s, 7 times

```json
{"amount#3": 44000, "type#2": 1}
```

### 10212 `SC_Item_Bag_Change_Ntf`

first seen at 462.9s, 1 times

```json
{"items#2": [{"is_new#3": true, "item_id#1": 11201002, "item_num#2": 2}, {"is_new#3": true, "item_id#1": 12230001, "item_num#2": 2}, {"is_new#3": true, "item_id#1": 21900001, "item_num#2": 1}], "reason#1": 112}
```

### 10217 `SC_Award_Show_Ntf`

first seen at 462.9s, 5 times

```json
{"items#1": [{"is_new#3": true, "item_count#2": 2, "item_id#1": 11201002}, {"item_count#2": 2000, "item_id#1": 1}, {"is_new#3": true, "item_count#2": 2, "item_id#1": 12230001}, {"item_count#2": 2000, "item_id#1": 1}, {"is_new#3": true, "item_count#2": 1, "item_id#1": 21900001}, {"item_count#2": 2000, "item_id#1": 1}], "source#3": 112, "type#2": 1}
```

### 23933 `SC_Player_Level_Reward_Claim_Rsp`

first seen at 462.9s, 1 times

```json
{"claimed_levels#2": ["010203"]}
```

### 20453 `SC_Achievement_Claim_Reward`

first seen at 478.5s, 4 times

```json
{"all_achievement_ids#2": ["a6b902"]}
```

### 23903 `SC_Profile_Query_Rsp`

first seen at 494.0s, 2 times

```json
{"query_result_list#2": [{"profile_data#2": {"achievement_low_count#17": 4, "character_unlock_count#13": 1, "decoration_id#8": 22240001, "gender#22": 1, "head_frame_id#6": 22220001, "head_icon_id#5": 22210012, "intel_center_level#15": 1, "level#4": 3, "name#2": "<redacted>", "name_code#3": "<redacted>", "platform_data#20": {"channel_name#2": "<redacted>", "channel_uid#3": "<redacted>", "plat_id#1": 3}, "realty_level#16": 1, "uid#1": <recorded-session-role-id>, "world_level#12": 1}}]}
```


# Rust 测试与验收用例对照

[验收矩阵](README.md)收录完整用户场景。下表为 235 组场景列出 403 处局部断言，对应 386 个具名测试。一个测试可能只覆盖某项操作的一个条件，也可能出现在多个用例中。每行最后一列限定证据范围。**这份索引不表示整行需求、原生实测或候选版本已通过。**

复核当前源码与两份 Release 测试回执时运行 `python -I -B .agents/work/parity/rust_cases.py <测试时间戳>`。时间戳取自[工作区测试](../../../scripts/distribution/workspace_tests.py)生成的报告。[核对程序](rust_cases.py)复验输入、日志、目标与完整测试名。只接受当次结果为 `ok` 的测试。被忽略、仅有相似名称或仅在另一目标成功的测试不能替代。

“默认”和“全部”分别表示默认特性与启用全部特性，“两种”要求分别通过。`unit` 标识单元测试目标，`test` 标识集成测试目标。测试名保留模块路径，便于按测试目标与函数名复查断言。

F-06 单独使用[常驻测试](../../../scripts/resident/README.md)和[系统结果](../system-results.md)中的原生计时、CPU、内存与窗口资源证据。程序调用、外设、跨屏焦点、外部服务、安装升级与输出验收仍须逐项参考各类别的完整记录。

## [基础框架与设置](01-foundation.md)

| 用例 | 特性 | 测试名 | 局部断言 |
| --- | --- | --- | --- |
| F-01 | 两种 | `unit/lexift_platform/native::identity::tests::mutex_lease_is_released_and_test_namespace_is_bounded` | 单实例互斥租约在释放后允许新实例取得，测试名称隔离 |
| F-02 | 两种 | `unit/lexift_settings/shortcuts::tests::recovery_is_visible_in_both_languages_and_follows_each_entry` | 两种界面语言中，入口故障与恢复选项一致 |
| F-03 | 两种 | `unit/lexift_platform/native::tests::switching_passthrough_retains_shell_and_composition_styles` | 切换穿透时保留既有 Shell 与合成窗口样式 |
| F-04 | 两种 | `unit/lexift_platform/native::tests::provider_cleanup_runs_once_at_destruction_not_at_borrow_end` | 窗口销毁时清理无障碍提供程序一次，借用结束时不提前释放 |
| F-04 | 两种 | `unit/lexift_panel/tests::closing_the_panel_releases_the_query_and_appearance_observer` | 关闭面板释放查询对象和外观观察器 |
| F-05 | 两种 | `unit/lexift_next/desktop::idle::tests::stale_timer_does_not_retire_a_recently_reopened_panel` | 过期的休眠定时器不能回收重开的面板 |
| F-05 | 两种 | `unit/lexift_next/desktop::idle::tests::provider_cleanup_has_one_pending_alarm_for_a_burst_of_closes` | 短时间连续关窗只保留一个延迟清理定时器 |
| F-07 | 两种 | `unit/lexift_next/desktop::actions::tests::every_registered_command_can_be_rendered_and_invoked_from_a_real_source_kind` | 注册命令都有可呈现且可调用的适用来源 |
| F-08 | 两种 | `unit/lexift_settings/pages::tests::guide_instructions_track_entry_availability_and_keep_shortcuts_operable` | 入口可用性变化反映在指南，快捷键操作仍可到达 |
| F-09 | 两种 | `unit/lexift_settings/tests::sidebar_keeps_the_keyboard_for_consecutive_page_changes` | 侧栏连续键盘切页不丢失焦点 |
| F-10 | 两种 | `unit/lexift_settings/tests::system_events_update_only_the_automatic_choice` | 系统外观变化只影响跟随系统选项 |
| F-11 | 两种 | `unit/lexift_ui/appearance::tests::palettes_keep_text_and_controls_readable` | 核对各配色的文字与控件对比度 |
| F-11 | 两种 | `unit/lexift_settings/tests::captions_and_swatches_are_whole_click_targets_in_narrow_windows` | 窄窗口下标题与色块均可点击 |
| F-12 | 两种 | `unit/lexift_storage/settings::tests::changing_the_display_language_preserves_the_recognition_choice` | 切换界面语言保留 OCR 偏好 |
| F-13 | 两种 | `unit/lexift_storage/settings::tests::publication_detects_external_replacement_before_rename` | 写入设置前检测外部替换 |
| F-14 | 两种 | `unit/lexift_settings/shortcuts::tests::invalid_and_cancelled_input_never_replaces_the_effective_key` | 快捷键草稿取消或无效时保留生效键 |
| F-15 | 两种 | `unit/lexift_settings/tests::exit_review_is_bound_to_the_same_save_and_releases_on_veto` | 退出审批只接受本次保存，否决后可继续编辑 |
| F-16 | 两种 | `unit/lexift_platform/links::tests::about_links_are_fixed_and_failures_are_retryable` | 关于页使用固定目标，失败允许重试 |
| F-17 | 两种 | `unit/lexift_next/desktop::context::data::tests::outstanding_system_reads_remain_bounded_when_the_window_reopens` | 窗口重开不能无限积压系统读取任务 |

## [智能快捷面板、划词与本地工具](02-panel.md)

| 用例 | 特性 | 测试名 | 局部断言 |
| --- | --- | --- | --- |
| P-01 | 两种 | `unit/lexift_platform/geometry::tests::scales_dimensions_only_and_avoids_top_and_left_taskbars` | 物理坐标只缩放尺寸，避开上方或左侧任务栏 |
| P-02 | 两种 | `unit/lexift_panel/tests::sources::clipped_list_keeps_search_and_selection_visible_after_keyboard_steps` | 列表裁切时键盘移动仍能看到搜索栏和选中行 |
| P-02 | 两种 | `unit/lexift_panel/tests::sources::preview_collapses_and_invalidates_prior_responses_on_the_same_object` | 重复展开和收起预览后丢弃上次响应 |
| P-03 | 两种 | `test/targets/blank_query_groups_by_input_then_recent_and_keeps_quit_last_in_app` | 空查询按数据来源和最近操作分组，退出位于应用组末尾 |
| P-03 | 两种 | `unit/lexift_panel/tests::sources::only_uninteracted_sessions_can_switch_to_late_selection` | 迟到的选区只会改变尚未交互的默认选择 |
| P-04 | 两种 | `test/targets/pinyin_and_initials_also_find_synonyms_and_disambiguate_homophones` | 全角拼音首字母、带音标拼音及同音别名命中 |
| P-04 | 两种 | `test/targets/match_strength_precedes_preferred_source_recency_and_registration_order` | 匹配强度优先于来源、最近使用和注册顺序 |
| P-04 | 两种 | `test/commands/display_locale_never_restricts_search_terms` | 搜索用词不受当前界面语言限制 |
| P-05 | 两种 | `unit/lexift_panel/tests::sources::query_and_ime_do_not_let_late_results_steal_target_or_preview` | 组字和搜索时，迟到的来源不夺走目标或预览 |
| P-05 | 两种 | `unit/lexift_panel/tests::marked_input_does_not_select_or_run_a_command` | 组字中不选择或执行命令 |
| P-06 | 两种 | `unit/lexift_panel/tests::no_match_is_inert_and_escape_dismisses_only_an_empty_query` | 区分清空查询、空查询关闭与无命中 |
| P-06 | 两种 | `unit/lexift_platform/native::dismissal::tests::ignore_initial_foreground_and_owned_menus_until_first_external_change` | 忽略初始焦点与自有菜单，识别后续外部窗口 |
| P-07 | 两种 | `unit/lexift_next/desktop::feedback::feedback_tests::panel_notices_occupy_one_row_and_leave_the_command_target_available` | 反馈限制在一行且原命令目标仍可用 |
| P-07 | 两种 | `unit/lexift_panel/tests::fast_submit_uses_the_new_query_once_until_key_release` | 连续确认在按键释放前只提交一次新查询 |
| P-08 | 两种 | `unit/lexift_tools/tests::statistics_preserve_graphemes_and_line_endings` | 统计按字素和换行核对 |
| P-08 | 两种 | `unit/lexift_panel/tests::sources::tools::count_stays_inline_and_does_not_leak_text_or_feed_the_query` | 统计内联显示且不会把正文带回搜索框 |
| P-09 | 两种 | `unit/lexift_tools/tests::transformations_are_lossless_except_explicit_outer_trimming` | 只在指定清理命令下去掉首尾空白 |
| P-09 | 两种 | `unit/lexift_panel/tests::sources::tools::trim_does_not_move_to_a_new_version_on_error` | 清理失败后不能以新版本代替原来源 |
| P-10 | 两种 | `unit/lexift_tools/tests::png_round_trips_translucent_and_invisible_rgb` | PNG 编解码保留半透明及全透明像素的颜色 |
| P-10 | 两种 | `unit/lexift_panel/tests::sources::tools::save_cancel_and_failure_keep_query_selection_and_expanded_preview` | 取消或保存失败时维持查询、选择和已展开的预览 |
| P-11 | 两种 | `unit/lexift_platform/selection::monitor::tracking::tests::double_click_only_completes_on_second_release_even_across_tick_rollover` | 双击只在第二次抬起时成立，含计时器回绕 |
| P-11 | 两种 | `unit/lexift_platform/selection::monitor::tracking::tests::forward_reverse_tiny_and_cross_window_drags` | 检查正反方向、微移和跨窗拖选 |
| P-12 | 两种 | `unit/lexift_platform/selection::windows::provider::bounds::tests::physical_bounds_round_outwards_and_preserve_disjoint_ranges` | 无障碍矩形向外取整并保留分离的范围 |
| P-12 | 两种 | `unit/lexift_platform/selection::windows::provider::chromium::nested::tests::nested_documents_never_guess_a_selection` | 嵌套文档不能猜测选区 |
| P-13 | 两种 | `unit/lexift_platform/selection::placement::tests::four_corners_and_disjoint_cross_screen_ranges_stay_clear` | 四角和跨屏非连续选区的工具条不遮字 |
| P-13 | 两种 | `unit/lexift_platform/selection::placement::tests::long_selection_collapses_and_fade_distances_are_physical` | 长选区合并及渐隐距离使用物理坐标 |
| P-14 | 两种 | `unit/lexift_platform/selection::windows::worker::tests::request_requires_its_version_and_exact_operation` | 选区工作进程只接受协议版本和操作都正确的请求 |
| P-15 | 两种 | `unit/lexift_platform/clipboard::windows::tests::fake_forbidden_partial_and_unreadable_delayed_data_abort_before_copy` | 模拟发现禁止、残缺或不可读的延迟格式时在复制前停止 |
| P-16 | 两种 | `unit/lexift_platform/clipboard::windows::tests::fake_new_version_identical_bytes_or_wrong_owner_never_overwrite` | 模拟第三方写入或相同内容的版本变化时禁止覆盖 |
| P-16 | 两种 | `unit/lexift_platform/clipboard::windows::tests::native_detached_gdi_bitmap_and_palette_survive_source_release` | GDI 位图和调色板脱离来源后仍可读 |

## [翻译、服务与凭证](03-translation.md)

| 用例 | 特性 | 测试名 | 局部断言 |
| --- | --- | --- | --- |
| T-01 | 两种 | `unit/lexift_next/desktop::translate::placement::tests::work_area_origin_and_overlap_are_physical` | 翻译窗口的跨屏落点考虑物理工作区原点及遮挡 |
| T-02 | 两种 | `unit/lexift_translate_ui/tests::closing_a_busy_view_releases_its_controller_and_callbacks` | 关闭工作中的视图释放控制器和回调 |
| T-03 | 两种 | `unit/lexift_translate_ui/tests::pinned_window_keeps_attribution_until_the_next_explicit_request` | 固定窗口保留本次结果归属直到下次明确请求 |
| T-03 | 两种 | `unit/lexift_translate_ui/tests::matching_text_and_serial_cannot_cross_instances` | 文字和序号相同也不能跨窗口接收结果 |
| T-04 | 两种 | `unit/lexift_translate_ui/tests::edits_discard_pending_and_final_output_including_same_length_replacement` | 改写原文后拒绝旧结果，覆盖等长替换 |
| T-04 | 两种 | `unit/lexift_translate_ui/tests::empty_and_escape_do_not_create_a_request` | 空输入或取消不会产生请求 |
| T-05 | 两种 | `test/service/language_compatibility_and_localized_statuses` | 服务支持的源和目标语言代码及双语状态 |
| T-05 | 两种 | `unit/lexift_translate_ui/tests::handoff::active_preedit_survives_language_changes_and_late_translation` | 切换语言和译文迟到均保留正在组字的范围 |
| T-06 | 两种 | `unit/lexift_translate_ui/layout::tests::output_grows_farther_than_source_and_both_are_bounded` | 原文和译文按不同上限扩展高度 |
| T-07 | 两种 | `unit/lexift_platform/speech::policy::tests::superseded_or_closed_sessions_cannot_stop_a_newer_request` | 已关闭或被替换的朗读不能停止后续请求 |
| T-07 | 两种 | `unit/lexift_platform/speech::policy::tests::segments_preserve_multilingual_boundaries_and_plain_text` | 分段朗读保留多语言边界及原文 |
| T-08 | 两种 | `unit/lexift_translation/client::tests::deepl_free_and_pro_selection_requires_neither_network_nor_a_real_vault` | 离线核对 DeepL 免费和专业端点选择 |
| T-08 | 两种 | `test/service/deepl_usage_is_separate_from_explicit_and_auto_translation` | 用量、显式源语和自动检测的请求分离 |
| T-09 | 两种 | `test/service/protocol::ollama_rechecks_cloud_capabilities_before_sending_text` | Ollama 发送原文前重查云模型能力 |
| T-09 | 两种 | `test/service/protocol::prompt_defaults::automatic_source_and_custom_templates_use_one_untouched_message_on_each_ollama_route` | Ollama 各路由保留自动源语和自定义模板 |
| T-10 | 两种 | `test/provider_routes/lm_studio_generates_by_exact_key_or_live_instance_not_shared_display_name` | LM Studio 以原生键或当前实例识别同名模型 |
| T-10 | 两种 | `test/provider_routes/lm_ownership::an_instance_reassigned_to_another_native_key_never_receives_text` | 实例改属其他原生键时不发送原文 |
| T-10 | 两种 | `test/provider_routes/lm_named_error_rejects_partial_chat_end_and_requires_an_explicit_new_request` | LM Studio 原生请求不保留历史或启用集成，拒绝带错误的部分汇总，另发明确请求恢复 |
| T-11 | 两种 | `test/provider_routes/deepseek_rechecks_selected_effort_before_posting_to_a_changed_model` | DeepSeek 模型变化时重查思考强度 |
| T-11 | 两种 | `test/provider_routes/deepseek_native_and_chat_send_only_supported_nondefault_sampling_fields` | DeepSeek 各协议只发送受支持的非默认采样项 |
| T-12 | 两种 | `test/service/protocol::lm_studio_requires_unique_ids_and_keeps_protocol_header_values_separate` | 各协议保留各自的请求头，拒绝重名标识 |
| T-12 | 两种 | `unit/lexift_service_settings/tests::protocols_keep_separate_drafts_and_enabled_state` | 不同协议的启用状态和草稿分别保存 |
| T-13 | 两种 | `test/service/protocol::all_native_and_compatible_protocols_freeze_prompts_and_verify_stream_completion` | 核对各协议从生成请求到流式结束的完整链路 |
| T-13 | 两种 | `test/service/protocol::interrupt::disconnected_and_cancelled_streams_never_return_partial_translation` | 中断或取消不能把部分内容当成完整译文 |
| T-13 | 两种 | `unit/lexift_translation/client::tests::lm_error_before_an_identical_partial_summary_cannot_complete_translation` | 逐字节读取流事件时，错误名或载荷类型均可使一致的局部汇总失败 |
| T-14 | 两种 | `unit/lexift_translation/client::tests::timeout::timed_out_body_returns_an_error_without_a_second_request` | 正文超时不发第二次请求 |
| T-14 | 两种 | `test/service/cancellation_interrupts_a_pending_response_and_no_empty_input_is_sent` | 取消正在等待的响应，阻止发送空输入 |
| T-15 | 两种 | `unit/lexift_service_settings/tests::overview_switch_persists_without_opening_a_connection` | 主页开关可保存且不会打开连接 |
| T-15 | 两种 | `unit/lexift_service_settings/tests::connection_changes_stay_in_the_form_until_applied` | 提交前连接变更只留在表单 |
| T-16 | 两种 | `unit/lexift_service_settings/tests::catalog_refresh_reconciles_the_retained_draft_before_reopening` | 刷新目录后按新状态核对草稿 |
| T-16 | 两种 | `test/service/protocol::interrupt::discovery_rejects_duplicates_and_stops_after_malformed_results` | 发现模型遇到重复或错误响应时停止 |
| T-17 | 两种 | `unit/lexift_service_settings/tests::enabled_model_options_stay_isolated_and_selection_is_an_explicit_save` | 模型选项相互隔离，明确保存才改变所选模型 |
| T-18 | 两种 | `unit/lexift_service_settings/options::tests::mode_uses_latest_capabilities_without_inventing_off_for_required_reasoning` | 按最新能力控制必选的思考模式 |
| T-18 | 两种 | `unit/lexift_service_settings/tests::prompt_requires_placeholder_can_undo_and_never_saves_on_reset` | 提示词校验占位符，支持撤销，重置本身不落盘 |
| T-19 | 两种 | `test/service/protocol::batch_is_serial_non_streaming_and_never_sends_custom_translation_prompt` | 模型批测串行且非流式，不带自定义翻译模板 |
| T-19 | 两种 | `test/service/protocol::interrupt::cancelled_batch_does_not_start_the_next_model` | 取消批测不再开始下一个模型 |
| T-20 | 两种 | `unit/lexift_service_settings/tests::credential_is_masked_saved_only_on_commit_and_never_in_toml` | 密钥遮蔽、明确保存及 TOML 中无密钥 |
| T-20 | 两种 | `unit/lexift_service_settings/tests::explicit_environment_choice_survives_key_deletion_without_loading_system_values` | 删除密钥后保留明确选择的环境来源，测试不读取真实环境值 |
| T-21 | 两种 | `unit/lexift_translation/store::tests::header_write_and_retirement_failures_restore_the_original_file_and_values` | 请求头写入或回收失败时恢复原文件和凭证 |
| T-21 | 两种 | `unit/lexift_translation/store::tests::credentials_are_scoped_rotated_and_never_serialized` | 凭证分域与轮换，不随配置序列化 |

## [OCR 与本地资源](04-ocr.md)

| 用例 | 特性 | 测试名 | 局部断言 |
| --- | --- | --- | --- |
| O-01 | 两种 | `unit/lexift_ocr/tests::fresh_state_is_read_only_missing_base_precedes_extension_and_cancel_precedes_load` | 无基础包时优先提示基础包，取消发生在加载前，初始状态检查只读 |
| O-02 | 两种 | `unit/lexift_capture/region::tests::zero_area_or_cancel_does_not_submit_and_next_drag_still_works` | 零面积或取消不提交，下一次拖选仍可用 |
| O-02 | 两种 | `unit/lexift_capture/region::tests::four_directions_cross_negative_origin_and_clip_each_monitor` | 四方向拖选跨越负坐标，按显示器裁剪 |
| O-03 | 两种 | `unit/lexift_ocr/inference::tests::reading_order_keeps_spaces_and_separate_rows` | 识别行序保留空格与独立换行 |
| O-03 | 两种 | `test/service/cancellation_interrupts_a_pending_response_and_no_empty_input_is_sent` | 翻译端拒绝空文本，取消可中断待处理响应 |
| O-04 | 两种 | `unit/lexift_ocr_ui/tests::stale_copy_completions_cannot_cross_window_or_result_identity` | 复制完成回调不能跨不同窗口或识别结果 |
| O-04 | 两种 | `unit/lexift_ocr_ui/tests::reversed_selection_and_keyboard_copy_all_have_independent_scope` | 反向选区与键盘复制全部有独立范围 |
| O-05 | 两种 | `unit/lexift_ocr/tests::straight_alpha_white_matte_and_input_limits` | 透明度按非预乘颜色在白底合成并校验输入上限 |
| O-06 | 两种 | `test/ocr_rounding/editable_pin_and_history_ocr_keep_original_corner_pixels` | 编辑中的贴图和历史识别保留原图角落 |
| O-06 | 两种 | `unit/lexift_picture_ui/tests::recognition::picture_recognition_passive_pin_keeps_browser_actions_and_cancels_when_closed` | 被动贴图关闭时取消识别 |
| O-07 | 两种 | `unit/lexift_picture/recognition::tests::picture_recognition_runs_only_first_and_latest_even_if_retired_results_arrive_late` | 图片识别队列只执行第一项及最新项 |
| O-07 | 两种 | `unit/lexift_picture_ui/tests::recognition::picture_recognition_preserves_canvas_and_history_while_ending_pan` | 识别过程中保留画布与历史，停止平移 |
| O-08 | 两种 | `unit/lexift_ocr_settings/tests::every_choice_matches_the_recognition_policy` | 两种界面的语言选项都与识别策略一致 |
| O-08 | 两种 | `unit/lexift_ocr_settings/tests::missing_korean_allows_turning_explicit_auto_off_but_not_on` | 缺少韩语资源时可以关闭自动韩语但不能打开 |
| O-08 | 两种 | `unit/lexift_storage/settings::tests::ocr_distinguishes_new_auto_and_explicit_interface_and_rejects_unknown_locales` | 区分自动与跟随界面，拒绝未知语言 |
| O-09 | 两种 | `unit/lexift_ocr/inference::tests::intersecting_crop_margins_share_glyph_context_without_combining_rows_or_columns` | 重叠裁剪保留字形上下文且不合并行列 |
| O-09 | 两种 | `unit/lexift_ocr/recognition::tests::rejects_logits_nonfinite_and_bad_shape` | 拒绝无穷或形状错误的推理结果 |
| O-10 | 两种 | `unit/lexift_ocr/tiles::tests::seams_merge_spatially_but_repeated_lines_remain` | 按空间合并接缝，重复文本行不会被抹去 |
| O-10 | 两种 | `unit/lexift_ocr/tiles::tests::windows_cover_tail_and_bound_memory` | 覆盖长图尾部且分块内存有界 |
| O-11 | 两种 | `unit/lexift_ocr/recognition::tests::calibration_is_finite_monotonic_and_model_specific` | 各模型校准有限且单调 |
| O-11 | 两种 | `unit/lexift_ocr/recognition::tests::korean_middle_run_preserves_neighboring_chinese` | 韩文片段两侧的中文保持原样 |
| O-12 | 两种 | `unit/lexift_ocr/slot::tests::deferred_release_does_not_deadlock_or_let_a_later_partial_request_win` | 推迟释放不死锁，后来不完整的请求不能胜出 |
| O-12 | 两种 | `unit/lexift_ocr/files::directory_lease_prevents_resource_rename_until_release` | 资源目录使用期间不能被重命名 |
| O-13 | 两种 | `unit/lexift_ocr/manifest::tests::catalog_binds_compatible_versions_and_all_licensed_payloads` | 资源目录绑定兼容版本与授权载荷 |
| O-13 | 两种 | `unit/lexift_ocr_settings/tests::opening_checks_local_storage_only_and_reports_a_bounded_busy_interval` | 打开资源页只查本机，忙碌状态有时限 |
| O-14 | 两种 | `unit/lexift_ocr_settings/jobs::tests::cancellation_during_real_staging_discards_progress_and_temporary_files` | 暂存中取消后丢弃进度和临时文件 |
| O-14 | 两种 | `unit/lexift_ocr/install::tests::whitelist_missing_extra_traversal_length_hash_and_cancellation` | 对资源白名单、路径、长度、摘要和取消逐项校验 |
| O-14 | 两种 | `unit/lexift_ocr/install::tests::activation_failure_restores_previous_and_never_replaces_valid_payload` | 启用失败恢复先前资源，现有有效载荷不被替换 |
| O-15 | 两种 | `unit/lexift_ocr_settings/tests::damaged_installations_are_removed_only_after_explicit_scoped_confirmation` | 仅在明确确认删除范围后移除损坏的资源 |
| O-15 | 两种 | `unit/lexift_ocr/tests::exclusive_lock_preserves_restart_marker_and_retry_after_close` | 独占锁下保留重启标记，释放后可以重试 |

## [截图、异形选区与长截图](05-screenshot.md)

| 用例 | 特性 | 测试名 | 局部断言 |
| --- | --- | --- | --- |
| S-01 | 两种 | `unit/lexift_next/desktop::studio::focus::tests::capture_hands_control_back_before_hiding_the_focused_ink_window` | 隐藏获得焦点的标注窗口之前先交还截图控制 |
| S-02 | 两种 | `unit/lexift_studio_ui/parameters::preset_tests::sibling_changes_keep_focus_fields_and_capture_specific_delay` | 编辑相邻选项时保留截图特有的延迟与焦点 |
| S-02 | 两种 | `unit/lexift_annotation_ui/tests::desktop_capture_row_fits_and_has_an_independent_action_for_each_delay` | 桌面标注截图菜单在窄宽度下容纳每个延迟动作 |
| S-03 | 两种 | `unit/lexift_studio_ui/geometry::tests::exact_position_can_span_displays_while_size_alone_fits_the_pointer_display` | 指定位置可跨屏，仅设大小时适配鼠标所在屏幕 |
| S-04 | 两种 | `unit/lexift_capture_settings/presets::tests::full_manager_preserves_identity_and_suppresses_stale_write_replies` | 完整预设列表仍按身份排除过期写入 |
| S-05 | 两种 | `unit/lexift_capture/save::tests::only_valid_fixed_size_presets_apply_without_position_or_delay` | 仅有效固定尺寸可用于不含位置与延迟的预设 |
| S-05 | 两种 | `unit/lexift_capture_settings/presets::tests::add_resize_failure_retry_copy_delete_and_confirmed_reset` | 预设新增、改尺寸、失败重试、复制、删除和确认重置 |
| S-06 | 两种 | `test/session/shared_frames_retain_native_pixels_across_the_seam_and_clip_missing_samples` | 跨屏接缝保留原始像素，缺失区域按范围剪裁 |
| S-06 | 两种 | `unit/lexift_screen_ui/tests::dimming_never_double_paints_a_seam_or_selected_pixel` | 跨屏遮罩不重复涂抹接缝和选中像素 |
| S-07 | 两种 | `unit/lexift_capture/element_candidate::tests::hierarchy_clips_deduplicates_and_preserves_scroll_only_inside_same_leaf` | 同一叶节点内滚轮遍历裁剪去重后的层级 |
| S-07 | 两种 | `unit/lexift_desktop_capture/elements::wire::tests::bounded_tree_round_trips_and_rejects_bad_parent_owner_and_lengths` | 候选树限制大小并拒绝非法父节点、归属和长度 |
| S-08 | 两种 | `unit/lexift_capture/region::tests::window_click_jitter_and_drag_threshold_preserve_the_original_origin` | 点击、轻微抖动和拖选阈值不改变按下原点 |
| S-08 | 两种 | `unit/lexift_capture/region::tests::screenshot_drag_preview_and_confirmation_include_both_physical_endpoints` | 预览和确认都包含拖动两端的物理像素 |
| S-09 | 两种 | `test/session/frozen_candidate_keyboard_and_refresh_are_distinct_transactions` | 确认选区时拒绝切换模式，刷新时核对显示器布局 |
| S-10 | 两种 | `unit/lexift_studio_ui/tests::tab_is_scoped_to_the_focused_unconfirmed_capture_surface` | Tab 只在有焦点且未确认的截图表面生效 |
| S-11 | 两种 | `unit/lexift_capture/region::editor_tests::crop_move_resize_all_handles_cancel_and_limits` | 裁切、移动和全方向缩放覆盖取消与边界 |
| S-12 | 两种 | `unit/lexift_capture/region::editor_tests::display_shortcut_uses_physical_monitor_bounds_and_cycles_the_desktop` | 显示器快捷操作使用物理边界并可遍历桌面 |
| S-12 | 两种 | `unit/lexift_capture/region::editor_tests::keyboard_physical_steps_limits_and_cancel_snapshot` | 键盘调整核对物理步长、限制和撤销快照 |
| S-13 | 两种 | `unit/lexift_studio_ui/tests::selection_size_stays_clear_of_the_toolbar_at_the_edges` | 屏幕边缘的尺寸标签避让工具条 |
| S-14 | 两种 | `unit/lexift_capture/region::editor_tests::numeric_position_clamps_the_whole_rectangle_at_negative_desktop_edges` | 负坐标屏幕边缘按整个矩形限制输入位置 |
| S-14 | 两种 | `unit/lexift_studio_ui/parameters::model::tests::signed_positions_and_invalid_disabled_fields_are_not_committed` | 有符号坐标和停用字段的无效内容不提交 |
| S-15 | 两种 | `unit/lexift_capture/region::aspect::tests::keyboard_and_numeric_share_limits_cancel_and_no_drift` | 键盘和数字输入使用相同宽高比限制，取消不漂移 |
| S-15 | 两种 | `unit/lexift_studio_ui/parameters::model::tests::linking_preserves_the_original_ratio_and_respects_last_axis` | 比例联动保留原始比例及最后修改的轴 |
| S-16 | 两种 | `unit/lexift_capture/snapshot::pixel::tests::physical_neighbors_cross_screens_and_do_not_fill_gaps_or_transparency` | 取样邻域支持跨屏，不填补缝隙或透明区域 |
| S-16 | 两种 | `unit/lexift_studio_ui/tests::release_monitor_owns_cross_seam_drag_and_color_modes_do_not_modify_rgba` | 跨屏拖动使用释放所在屏幕，切换颜色模式不修改原值 |
| S-17 | 两种 | `unit/lexift_capture/rounding::tests::rounded_corners_preserve_interior_and_share_fractional_coverage_with_preview` | 圆角内区不变，预览与输出的边缘覆盖率相同 |
| S-17 | 两种 | `unit/lexift_studio_ui/style::state::tests::automatic_keeps_only_latest_complete_edit_and_rejects_retired_replies` | 自动应用只保留最后完成的编辑并拒绝旧回执 |
| S-18 | 两种 | `unit/lexift_capture/cursor::tests::cursor_patches_respect_negative_coordinates_holes_and_display_coverage` | 光标覆盖考虑负坐标、镂空和显示器边界 |
| S-19 | 两种 | `unit/lexift_studio_ui/tests::refresh_commits_both_displays_and_keeps_ink_history` | 刷新两块显示器并保留标注历史 |
| S-20 | 两种 | `unit/lexift_capture/layers::tests::visible_layers_share_preview_and_output_mask_across_desktop_gap` | 多层可见区域在预览和输出使用同一遮罩 |
| S-21 | 两种 | `unit/lexift_capture/polygon::tests::double_click_keeps_a_short_draft_and_can_place_its_closing_vertex` | 双击能添加闭合顶点，过短草稿不丢失 |
| S-22 | 两种 | `unit/lexift_capture/freehand::tests::confirmed_freehand_matches_reference_clipboard_alpha` | 自由手绘确认后的透明度与独立参考相符 |
| S-23 | 两种 | `unit/lexift_capture/polygon::tests::adjusting_a_shape_preserves_a_hole_in_the_confirmed_mask` | 调整形状后保留已确认的孔洞 |
| S-23 | 两种 | `unit/lexift_capture/combine::tests::oversized_addition_does_not_change_mask_or_history` | 加选超限时不修改遮罩或历史 |
| S-24 | 两种 | `test/session/freehand_hole_survives_a_disjoint_union_drag_and_keyboard_move` | 分离区域合并、拖动及键盘移动后仍保留手绘孔洞 |
| S-25 | 两种 | `unit/lexift_capture/layers::tests::annotation_clip_matches_frozen_composite_for_holes_and_negative_origin` | 负原点与孔洞下的标注裁剪与冻结合成一致 |
| S-26 | 两种 | `unit/lexift_capture/batch::tests::retry_ignores_published_items_and_rejects_stale_results` | 批量重试跳过已发布项并拒绝过期回执 |
| S-27 | 两种 | `unit/lexift_studio_ui/input::output_tests::held_stroke_is_resolved_before_dispatch_and_cannot_reappear_on_retry` | Enter、复制、保存、快速保存和贴图都先结算当前笔画 |
| S-28 | 两种 | `unit/lexift_studio_ui/input::output_tests::even_enter_exports_only_confirmed_polyline_nodes` | 按 Enter 导出时只保留已确认的多段线节点 |
| S-29 | 两种 | `unit/lexift_next/desktop::publication::automatic::tests::limit_counts_the_active_writer_and_preserves_the_original_pixels_and_name` | 自动输出队列保留原像素和文件名，容量含活动写入 |
| S-30 | 两种 | `unit/lexift_capture/save::tests::local_destinations_require_real_components_and_decode_once` | 本地目标要求真实路径组成且只解码一次 |
| S-30 | 两种 | `unit/lexift_capture/save::tests::tags_round_trip_are_bounded_and_edits_are_compare_and_swap_ready` | 路径标签容量受限，编辑可核对原版本 |
| S-31 | 两种 | `unit/lexift_platform/export::tests::suffix_rules_reject_disguised_and_mismatched_names` | 文件扩展名检查拒绝伪装或与格式不一致的名称 |
| S-32 | 两种 | `unit/lexift_capture/filename::tests::rejects_unsafe_or_invalid_prefixes` | 非法或不安全的文件名前缀不生效 |
| S-33 | 两种 | `unit/lexift_capture_settings/tests::cancellation_does_not_enable_auto_save_and_retry_is_explicit` | 取消目录选择不会开启自动保存，需要明确重试 |
| S-34 | 两种 | `unit/lexift_next/desktop::studio::frames::tests::replay_rejects_moved_or_missing_displays_and_drops_cancelled_work` | 屏幕变化拒绝回放，取消后丢弃未完工作 |
| S-34 | 两种 | `unit/lexift_next/desktop::studio::frames::tests::replay_uses_old_pixels_by_bounds_and_current_dpi_and_surface_order` | 按原范围取旧图像，按当前缩放和表面顺序呈现 |
| S-35 | 两种 | `unit/lexift_studio_ui/scroll::tests::shortcuts_keep_new_capture_clear_and_export_distinct` | 长图等待与采集中按 L 分别触发开始和清空 |
| S-36 | 两种 | `unit/lexift_desktop_capture/scroll::viewport::tests::reject_gaps_overlap_and_excessive_stitch_buffers` | 缺口、重叠和拼接缓冲区超限被拒绝 |
| S-37 | 两种 | `unit/lexift_capture/long_capture::tests::both_axes_grow_at_either_boundary_and_resume_after_cropping` | 两轴分别支持从两端扩展并在裁剪后继续 |
| S-38 | 两种 | `unit/lexift_capture/long_capture::tests::horizontal_fixed_columns_are_kept_once_through_preview_trim_and_continuation` | 水平固定列在预览、裁剪和续接后只保留一次 |
| S-38 | 两种 | `unit/lexift_capture/long_capture::tests::fixed_edges_are_kept_once_in_export_and_preview` | 预览和输出只保留一套固定边缘 |
| S-39 | 两种 | `unit/lexift_next/desktop::scrolling::worker::tests::stale_automatic_epoch_exits_before_resolving_a_target` | 过期的自动滚动请求在查找目标前结束 |
| S-39 | 两种 | `unit/lexift_next/desktop::scrolling::worker::tests::settling_waits_for_a_recent_wheel_and_expires_on_uncertainty` | 等待最近滚轮动作稳定，不确定时到期停止 |
| S-40 | 两种 | `unit/lexift_capture/long_capture::tests::reverse_trim_uses_the_leading_edge_after_prepend_on_either_axis` | 两轴反向插入后从正确的前缘裁剪 |
| S-40 | 两种 | `unit/lexift_capture/long_capture::tests::trim_uses_the_live_frame_and_preserves_fixed_bands_and_continuation` | 裁剪使用当前帧且保留固定带与续接 |
| S-41 | 两种 | `unit/lexift_next/desktop::scrolling::worker::tests::resume_revalidates_the_last_anchor_before_reporting_a_running_state` | 恢复前重新核对最后锚点 |
| S-42 | 两种 | `unit/lexift_studio_ui/scroll::tests::shortcuts_keep_new_capture_clear_and_export_distinct` | 长图编辑、识别、复制、两种保存和贴图的快捷操作分别派发 |

## [屏幕标注与共享文档](06-annotation.md)

| 用例 | 特性 | 测试名 | 局部断言 |
| --- | --- | --- | --- |
| A-01 | 两种 | `unit/lexift_annotation_ui/canvas::fonts::tests::last_canvas_retires_the_ui_layout_cache` | 最后一个画布关闭后释放界面布局缓存 |
| A-02 | 两种 | `unit/lexift_annotation_ui/tests::every_toolbar_command_is_localized_and_stays_inside_narrow_displays` | 工具条命令有双语名称且不越出窄屏 |
| A-02 | 两种 | `unit/lexift_annotation_ui/tests::closing_a_temporary_parameter_keeps_the_canvas_keyboard_path` | 关闭临时参数面板后画布仍可通过键盘操作 |
| A-03 | 两种 | `unit/lexift_annotation/annotation::tests::edit_scope_matrix_keeps_families_distinct_and_freehand_locked` | 按工具类别限定可编辑的对象，自由笔画不开放变形 |
| A-04 | 两种 | `unit/lexift_annotation/annotation::tests::filtered_hit_skips_foreign_overlays_and_scope_survives_undo_and_clear` | 限定命中时跳过其他类别遮挡，撤销清除后仍保留范围 |
| A-04 | 两种 | `unit/lexift_annotation/annotation::tests::rotated_text_handles_hit_resize_and_undo` | 旋转文字控制点可命中、缩放和撤销 |
| A-05 | 两种 | `test/document/keyboard_scope_and_fixed_watermark_template_avoid_unintended_commands` | 检查数字、减号、等号的选工具范围 |
| A-05 | 两种 | `unit/lexift_annotation_ui/tests::key_tools_observe_theme_and_switch_during_capture_without_committing` | 主题变化和绘制过程中的工具快捷键不误提交 |
| A-06 | 两种 | `unit/lexift_annotation/annotation::tests::clear_all_restores_entire_document_numbering_and_global_cuts_but_teardown_does_not` | 清空撤销恢复文档、编号与擦除，销毁不复活历史 |
| A-06 | 两种 | `unit/lexift_annotation/annotation::history_tests::history_redo_sequence_watermark_erase_clear_and_teardown` | 序号、水印、擦除、清空和销毁时的重做 |
| A-07 | 两种 | `unit/lexift_annotation_ui/tests::palette_and_style_controls_change_selected_object_then_undo` | 调色板和样式控件作用于选中对象，支持撤销 |
| A-07 | 两种 | `unit/lexift_annotation/annotation::tests::continuous_style_adjustment_is_one_undo_step` | 连续调整样式归为一次撤销 |
| A-08 | 两种 | `unit/lexift_annotation/font_service::defaults::tests::actual_default_names_have_selectable_glyph_sources` | 默认字体名称有可选的字形来源 |
| A-08 | 两种 | `unit/lexift_annotation_ui/tests::closing_while_fonts_load_releases_the_canvas_and_reopening_starts_idle` | 字体加载中关闭并重开时释放旧画布且新窗口空闲 |
| A-09 | 两种 | `unit/lexift_annotation/annotation_render::tests::geometry_hover_follows_rectangle_and_ellipse_without_edit_handles` | 矩形和椭圆的悬停轮廓与几何匹配 |
| A-09 | 两种 | `test/document/all_sixteen_tools_render_real_pixels_and_round_trip_undo_on_mixed_dpi` | 混合缩放下十六种工具绘制出实际像素并能撤销重做 |
| A-10 | 两种 | `unit/lexift_annotation/annotation_render::tests::renders_negative_origin_and_multiple_spotlights` | 在负原点同时绘制多个聚光灯 |
| A-10 | 两种 | `unit/lexift_annotation_ui/tests::spotlight_border_controls_follow_the_actual_object` | 边框控件反映当前聚光灯对象 |
| A-11 | 两种 | `unit/lexift_annotation/annotation_render::tests::brush_dashes_round_caps_and_alpha` | 笔刷虚线、端帽和透明度 |
| A-11 | 两种 | `unit/lexift_annotation/annotation_render::tests::highlighter_hover_adds_only_a_blue_outline` | 荧光笔悬停仅增加轮廓 |
| A-12 | 两种 | `unit/lexift_annotation/annotation::tests::straight_arrow_midpoint_bends_and_snaps_back_to_straight` | 直箭头中点可拉弯并吸附回直线 |
| A-12 | 两种 | `unit/lexift_annotation/annotation::tests::curved_arrow_uses_its_visible_midpoint_for_hit_and_edit` | 曲线箭头按可见中点命中并编辑 |
| A-13 | 两种 | `unit/lexift_annotation/annotation::tests::smooth_filled_polyline_hits_interior_and_keeps_editable_nodes` | 平滑填充折线可命中内部且保留节点 |
| A-13 | 两种 | `unit/lexift_annotation/annotation_render::tests::endpoint_choices_distinguish_open_closed_and_absent_heads` | 区分空心、实心和无箭头端点 |
| A-14 | 两种 | `unit/lexift_annotation/annotation::tests::magnifier_source_and_output_edit_independently_with_undo` | 采样和显示区域可分别编辑并撤销 |
| A-14 | 两种 | `unit/lexift_annotation/annotation_render::mosaic_lens::tests::lens_mapping_respects_zoom_shape_and_negative_source_coordinates` | 缩放、轮廓和负坐标下的采样映射 |
| A-15 | 两种 | `unit/lexift_annotation/annotation_text::tests::pointer_uses_shared_multiline_utf8_positions_after_rotation` | 文字旋转后仍按多行 UTF-8 位置命中 |
| A-15 | 两种 | `unit/lexift_annotation/annotation::tests::text_arrow_toggle_bend_endpoint_and_undo_share_arrow_geometry` | 文字链接箭头开关、弯折、端点与撤销 |
| A-16 | 两种 | `unit/lexift_annotation_ui/tests::watermark::all_eleven_timestamp_presets_are_reachable_from_a_narrow_watermark_form` | 窄水印面板可访问十一种时间模板 |
| A-16 | 两种 | `unit/lexift_annotation_ui/tests::fonts::watermark_style_edits_preserve_the_time_captured_at_application` | 编辑样式保留添加水印时的时间 |
| A-16 | 两种 | `unit/lexift_annotation/annotation_text::tests::single_watermark_positions_use_each_monitor_origin` | 单点水印位置按各屏原点计算 |
| A-17 | 两种 | `unit/lexift_annotation/annotation::sequence::tests::placement_creation_and_movement_share_one_undo_and_cancel_restores_selection` | 序号创建和移动共享一次撤销，取消后恢复选择 |
| A-17 | 两种 | `unit/lexift_annotation/properties::tests::changes_to_an_earlier_number_do_not_renumber_future_badges` | 修改已有序号不重排后续徽标 |
| A-18 | 两种 | `unit/lexift_annotation/annotation::sequence::tests::caption_hit_and_curved_connector_follow_badge_at_both_dpi_scales` | 双缩放下说明命中及曲线连接跟随徽标 |
| A-18 | 两种 | `test/document/clicking_a_sequence_caption_edits_it_but_a_drag_never_reopens_the_editor` | 单击编辑序号说明，拖动不再打开编辑器 |
| A-19 | 两种 | `unit/lexift_annotation/annotation_render::mosaic::tests::gaussian_rgba_lanes_match_scalar_reference_including_edges_and_reused_buffers` | 高斯滤镜的四个色彩通道、边缘及复用缓冲区与标量实现相符 |
| A-19 | 两种 | `unit/lexift_annotation/annotation_render::mosaic::tests::round_brush_masks_only_its_footprint_and_samples_lower_marks` | 圆形笔刷只影响覆盖区并采样较低层标注 |
| A-20 | 两种 | `unit/lexift_annotation/annotation::sticker::tests::sticker_scope_geometry_texture_and_undo_are_independent_from_live_mosaic` | 贴纸的几何、纹理、作用域与撤销独立于马赛克 |
| A-20 | 两种 | `unit/lexift_annotation/annotation_sticker::tests::image_orientation_does_not_rotate_sticker_brush_coverage_or_area_bounds` | 图片方向变化不旋转贴纸笔刷覆盖范围 |
| A-21 | 两种 | `unit/lexift_annotation/eraser::tests::annotation_erase_brush_fast_segments_single_point_overlaps_and_later_drawing` | 擦除笔刷覆盖快速移动、单点、重叠及后续新增笔画 |
| A-21 | 两种 | `unit/lexift_annotation/eraser::tests::annotation_erase_rectangle_four_directions_blank_repeat_cancel_and_undo` | 矩形擦除覆盖四方向、重复、空白、取消与撤销 |
| A-22 | 两种 | `test/document/desktop_save_freezes_uncommitted_text_and_keeps_the_live_request_and_history` | 桌面保存时冻结未提交文字并保留活动请求和历史 |
| A-23 | 两种 | `test/recording/fresh_frame_drives_mask_and_blur_at_negative_edges_and_reuses_distant_tiles` | 实时帧驱动负边缘滤镜，远处图块复用 |
| A-23 | 两种 | `test/recording/a_transient_pen_stroke_is_recordable_without_mutating_the_editor` | 临时笔画可录制且不修改编辑文档 |

## [图片、文字与实时窗口贴图](07-pins.md)

| 用例 | 特性 | 测试名 | 局部断言 |
| --- | --- | --- | --- |
| N-01 | 两种 | `unit/lexift_next/desktop::pictures::import::tests::displayed_clipboard_pin_preserves_unassociated_alpha_and_updates_its_own_row` | 剪贴板贴图保留未预乘透明度且更新自身条目 |
| N-01 | 两种 | `test/pins/history_pin_uses_saved_output_until_edited_and_keeps_the_original` | 历史贴图编辑前沿用已保存输出并保留原图 |
| N-02 | 两种 | `test/pins/presets_wheel_anchors_and_drag_leave_a_visible_grip_without_orientation_drift` | 拖动与滚轮缩放后仍有可见的拖动区域 |
| N-03 | 两种 | `test/pins/repeated_close_restore_consumes_one_record_and_shutdown_releases_all_frames` | 关闭和恢复后保留已关闭的阴影和置顶设置 |
| N-03 | 两种 | `test/pins/every_opacity_and_window_decoration_is_local_to_its_acknowledged_pin` | 多张贴图的置顶和阴影默认开启，单独切换与恢复互不干扰 |
| N-04 | 两种 | `test/pins/presets_wheel_anchors_and_drag_leave_a_visible_grip_without_orientation_drift` | 预设和滚轮缩放保持物理锚点且无方向漂移 |
| N-05 | 两种 | `test/pins/square_rotations_and_geometry_undo_respect_the_lock_but_color_and_output_remain_available` | 锁定限制旋转和几何撤销，仍可调色和输出 |
| N-05 | 两种 | `unit/lexift_picture_ui/tests::locked_menu_disables_geometry_for_keyboard_mouse_and_accessibility` | 键盘、鼠标和无障碍入口都遵守几何锁定 |
| N-06 | 两种 | `test/pins/restoring_input_disarms_late_enables_and_partial_failures_keep_unrelated_state` | 恢复输入后拒绝迟到的穿透请求，局部故障不影响无关设置 |
| N-06 | 两种 | `unit/lexift_platform/native::tests::switching_passthrough_retains_shell_and_composition_styles` | 穿透切换保留系统外壳和合成样式 |
| N-07 | 两种 | `test/pins/restoring_input_disarms_late_enables_and_partial_failures_keep_unrelated_state` | 恢复输入的部分失败保留指定贴图的六成不透明度 |
| N-07 | 两种 | `test/pins/every_opacity_and_window_decoration_is_local_to_its_acknowledged_pin` | 五档不透明度只在新请求确认后生效，逐档拒绝、重试和旧回执不改变另一张贴图 |
| N-08 | 两种 | `test/pins/hidden_and_suspended_are_distinct_and_a_single_edit_owns_the_session` | 同时只有一张图取得编辑会话 |
| N-08 | 两种 | `unit/lexift_picture_ui/tests::copy::pin_menu_copy_uses_one_request_without_an_extra_output_event` | 菜单复制每次只提交一次 |
| N-09 | 两种 | `test/pins/large_zoom_is_sampled_only_at_viewport_extent` | 大倍率仅在视口范围内采样 |
| N-09 | 两种 | `unit/lexift_picture_ui/tests::crop_and_resize_are_transactions` | 裁剪和缩放按事务提交 |
| N-10 | 两种 | `test/pins/square_rotations_and_geometry_undo_respect_the_lock_but_color_and_output_remain_available` | 锁定后颜色操作仍可用，方图旋转仍受限制 |
| N-11 | 两种 | `unit/lexift_picture_ui/tests::copy::pin_menu_save_preserves_the_entry_request_and_accepts_a_fresh_retry` | 菜单保存按本次入口确认并允许新重试 |
| N-11 | 两种 | `unit/lexift_picture_ui/tests::recognition::picture_recognition_passive_pin_keeps_browser_actions_and_cancels_when_closed` | 被动贴图识别保持原有浏览操作且关闭后取消 |
| N-12 | 两种 | `unit/lexift_picture/text::tests::reject_empty_or_unrepresentable_text_without_shortening` | 拒绝空文本或超出可表示范围的文本，不静默截短 |
| N-13 | 两种 | `unit/lexift_picture/text::tests::large_selection_preserves_logical_lines_and_utf8_boundaries_after_earlier_crlf` | 长选区保留 CRLF 后的逻辑行和 UTF-8 边界 |
| N-13 | 两种 | `unit/lexift_picture_ui/tests::text_pin_shortcuts_keep_crlf_and_suppress_stale_completion` | 文字贴图快捷操作保留换行并抑制过期回执 |
| N-14 | 两种 | `unit/lexift_studio_ui/input::live_pin_tests::live_pin_can_target_a_hovered_window` | 实时贴图可以使用悬停的窗口 |
| N-14 | 两种 | `unit/lexift_live_pin/geometry::tests::move_dpi_shrink_pause_restore_without_drift` | 窗口移动、跨缩放、变小、暂停与恢复保持坐标 |
| N-15 | 两种 | `test/pins/live_pin_changes_size_in_place_and_freezes_only_once` | 存在实时图时拒绝插入第二张 |
| N-16 | 两种 | `unit/lexift_picture_ui/tests::freezing_discards_queued_content_and_rejects_late_delivery` | 冻结后移除等待中的内容并拒绝迟到帧 |
| N-16 | 两种 | `test/pins/live_pin_changes_size_in_place_and_freezes_only_once` | 原位置改变实时图大小且只能冻结一次 |
| N-17 | 两种 | `test/pins/hidden_and_suspended_are_distinct_and_a_single_edit_owns_the_session` | 区分主动隐藏与临时挂起 |
| N-17 | 两种 | `unit/lexift_picture_ui/tests::copy::bulk_visibility_rejects_drag_edit_ocr_save_and_copy_without_queuing` | 批量切换期间不排队执行拖动、编辑、识别和输出 |
| N-18 | 两种 | `unit/lexift_picture_ui/tests::pin_manager_keyboard_uses_identity_and_confirmed_live_close` | 管理器键盘操作核对身份，关闭实时贴图需要确认 |
| N-19 | 两种 | `test/pins/restore_follows_the_saved_physical_area_until_it_is_unreachable` | 优先恢复上次保存的物理位置，超出可见区才重新放置 |
| N-20 | 两种 | `test/pins/repeated_close_restore_consumes_one_record_and_shutdown_releases_all_frames` | 重复恢复只消费一条记录，退出后释放全部帧 |

## [图片导入、编辑与导出](08-image-editor.md)

| 用例 | 特性 | 测试名 | 局部断言 |
| --- | --- | --- | --- |
| I-01 | 两种 | `test/io/import_validates_encoding_limits_and_cancellation_independently_of_name` | 依据实际编码、容量限制与取消信号决定是否导入 |
| I-01 | 两种 | `test/io/jpeg_orientation_uses_integer_source_pixels_for_all_eight_tags` | JPEG 的八个方向标签按整数像素映射 |
| I-02 | 两种 | `unit/lexift_next/desktop::pictures::import::tests::clipboard_import_rechecks_identity_before_reporting_empty_or_showing_pixels` | 剪贴板导入在显示或报告空内容前重查身份 |
| I-02 | 两种 | `unit/lexift_platform/clipboard::windows::pin::tests::never_mix_versions_or_continue_after_authority_changes` | 读取期间权限或版本变化时禁止混用像素 |
| I-03 | 两种 | `test/documents/decorated_images_become_a_padded_baseline_once_ordinary_marks_stay_editable` | 装饰展平一次并保留后续普通标注的可编辑性 |
| I-04 | 两种 | `unit/lexift_picture_ui/tests::fit::fitted_view_tracks_final_physical_size_but_manual_zoom_preserves_the_center` | 适应视图跟随物理大小，手动缩放保留中心 |
| I-05 | 两种 | `unit/lexift_picture/viewport::precise_tests::editor_zoom_uses_bounded_steps_and_does_not_carry_partial_wheel_across_fit` | 缩放有界，适应视图后不沿用之前的不完整滚轮增量 |
| I-05 | 两种 | `unit/lexift_picture/viewport::precise_tests::pan_escape_loss_and_fit_are_view_only` | 平移、取消、丢失焦点和适应视图不修改图像 |
| I-06 | 两种 | `unit/lexift_annotation/image_transform::tests::orientation_crop_and_annotation_share_history_and_restore_baseline` | 方向、裁剪和标注共享历史并能回到原始状态 |
| I-07 | 两种 | `unit/lexift_annotation/image_crop::tests::crop_eight_handles_minimum_and_bounded_move` | 裁剪的八处手柄、最小限制与移动边界 |
| I-08 | 两种 | `unit/lexift_annotation/image_transform::tests::all_orientations_roundtrip_pixels_boundaries_and_composition` | 全方向的像素、边界和组合变换可往返 |
| I-09 | 两种 | `unit/lexift_annotation/image_color::tests::contrast_midpoint_endpoints_reset_and_mixed_history` | 对比度中点、极值、重置与混合历史 |
| I-10 | 两种 | `test/documents/dimensions_accept_whole_width_digits_without_losing_the_fraction` | 接受全角数字且不丢失小数部分 |
| I-10 | 两种 | `unit/lexift_picture_ui/tests::crop_and_resize_are_transactions` | 裁剪和实际尺寸变更按事务处理 |
| I-11 | 两种 | `unit/lexift_annotation/editor::pixels::tests::projected_new_sequence_brush_watermark_and_arrow_share_the_document_ratio` | 缩放后新增序号、笔刷、水印与箭头共用文档比例 |
| I-11 | 两种 | `unit/lexift_annotation/editor::pixels::tests::projected_text_keeps_the_source_size_outside_the_input_range` | 投影文字超出输入范围时仍保持来源尺寸 |
| I-12 | 两种 | `test/documents/crop_orientation_color_resize_and_marks_share_one_reversible_timeline` | 裁剪、方向、调色、缩放和标记共享一条可逆历史 |
| I-13 | 两种 | `test/io/original_version_is_checked_and_only_successful_exports_change_the_next_target` | 核对原文件版本，只有成功导出才更改后续目标 |
| I-13 | 两种 | `test/ocr_rounding/only_presentation_is_removed_from_edited_ocr_input` | 识别输入只移除展示装饰 |
| I-14 | 两种 | `unit/lexift_annotation/image_color::tests::exact_premultiplied_colors_and_combinations` | 核对预乘颜色及组合 |
| I-14 | 两种 | `unit/lexift_annotation/image_color::tests::contrast_and_brightness_match_independent_reference_for_every_alpha` | 逐个透明度对照亮度和对比度独立参考 |
| I-15 | 两种 | `unit/lexift_annotation/image_resize::tests::coverage_bilinear_alpha_identity_and_cancellation` | 面积、双线性、透明度、等尺寸与取消 |
| I-15 | 两种 | `unit/lexift_annotation/image_resize::tests::export_resize_combines_independent_axis_filters_and_preserves_alpha` | 导出支持两轴分别选择滤镜并保留透明度 |
| I-16 | 两种 | `test/documents/previews_keep_only_the_latest_candidate_and_count_shared_resources_once` | 预览只保留最新候选，资源共享时不重复计费 |
| I-16 | 两种 | `unit/lexift_picture_ui/tests::close_cancels_output_and_failed_save_keeps_dirty_document` | 关闭时取消输出，保存失败保留未保存的文档 |

## [屏幕录制与实时声音](09-recording.md)

| 用例 | 特性 | 测试名 | 局部断言 |
| --- | --- | --- | --- |
| R-01 | 两种 | `unit/lexift_recorder/session::tests::outward_expansion_preserves_selection_and_monitor_edges` | 对齐扩展时保留选区且不越过显示器边缘 |
| R-01 | 两种 | `unit/lexift_recorder/protocol::tests::validation_precedes_all_system_access` | 在接触系统资源前先校验准备请求 |
| R-02 | 两种 | `unit/lexift_recorder/session::tests::countdown_is_monotonic_cancellable_and_requires_retirement_before_capture` | 倒计时使用单调时钟，可取消且必须先退役才可采集 |
| R-02 | 两种 | `unit/lexift_recorder/session::tests::failed_countdown_preserves_configuration_and_layout_loss_retires_the_task` | 倒计时失败保留设置，布局失效时结束任务 |
| R-02 | 两种 | `unit/lexift_recorder/service::start::tests::only_a_presented_start_can_pass_with_the_original_window_epoch` | 只有完成呈现且窗口版本匹配时才可开始 |
| R-02 | 两种 | `unit/lexift_recorder/service::start::tests::delayed_confirmation_cannot_complete_or_discard_a_replacement` | 迟到的画面确认不得完成或取消新请求 |
| R-03 | 两种 | `unit/lexift_recorder/session::tests::video_bitrate_and_configuration_are_atomic_and_mutually_exclusive` | 视频初始设置、码率和互斥配置原子生效 |
| R-04 | 两种 | `unit/lexift_recorder_ui/tests::shortcut_feedback_keeps_the_clock_visible_and_the_controls_live` | 快捷键提示保留计时显示与按钮可用性 |
| R-05 | 两种 | `unit/lexift_rendering/tests::an_old_ticket_or_monitor_cannot_switch_another_session` | 错误显示器或旧操作令牌不可切换另一场录制 |
| R-05 | 两种 | `unit/lexift_platform/feature_keys::windows::tests::independent_transactions_hold_old_bindings_until_commit` | 独立注册事务在成功提交前保留原有绑定 |
| R-06 | 两种 | `unit/lexift_recorder_ui/tests::confirmed_configuration_owns_pending_gate_and_menus` | 配置等待和菜单遵守已确认的状态 |
| R-07 | 两种 | `unit/lexift_recorder/session::tests::pause_allows_annotations_but_resume_requires_acknowledgement` | 暂停时可标注，继续须等待确认 |
| R-07 | 两种 | `unit/lexift_media/clock::tests::pause_resume_and_duplicate_commands_preserve_active_time` | 重复操作和暂停恢复不改变实际活动时间 |
| R-08 | 两种 | `unit/lexift_recorder/session::tests::finish_waits_for_final_content_and_save_cancel_keeps_artifact` | 等待最终内容后才封尾，取消保存保留成片 |
| R-08 | 两种 | `unit/lexift_recorder/windows::bridge::tests::only_a_fresh_final_slot_closes_the_producer_pipe` | 只有足够新的最终帧才结束工作进程输出 |
| R-08 | 全部 | `unit/lexift_recorder/windows::guarded::both_markers_must_match_at_the_sealed_ink_tail` | 封尾笔迹需同时匹配两个标记 |
| R-09 | 两种 | `unit/lexift_recorder/pixels::tests::nv12_known_bt709_blocks_and_dimensions` | 对照 BT.709 参考色块检查 NV12 与尺寸 |
| R-09 | 两种 | `unit/lexift_recorder/pixels::tests::tails_and_unaligned_regions_match_both_conversion_paths` | 尾部和非对齐区域的两条转换路径相符 |
| R-10 | 两种 | `unit/lexift_recorder/windows::bridge::tests::only_the_opening_frame_may_catch_up_once_without_losing_a_static_sample` | 仅初始帧可补取一次且不丢失静止样本 |
| R-10 | 两种 | `unit/lexift_media/clock::tests::static_and_delayed_sources_do_not_shorten_output` | 静止与延迟帧不缩短成片 |
| R-11 | 两种 | `test/recording/independent_source_markers_follow_local_effects_on_a_full_hd_recording` | 全高清录屏上用独立来源标记核对局部效果 |
| R-11 | 两种 | `unit/lexift_media/reader::tests::native_two_dimensional_samples_preserve_distinct_luma_and_chroma_rows` | 原生二维媒体样本的亮度和色度行互不混用 |
| R-12 | 两种 | `unit/lexift_recorder/session::tests::interrupted_clip_can_be_saved_without_restoring_invalid_layout` | 受中断的片段可保存且不恢复无效显示布局 |
| R-12 | 两种 | `unit/lexift_recorder/windows::window_tests::validation_cannot_accept_frames_from_either_side_of_a_style_race` | 窗口样式切换期间不接受争用两侧的帧 |
| R-12 | 两种 | `unit/lexift_recorder/service::start::tests::abandoned_presentation_release_and_shutdown_disconnect_the_waiter` | 放弃呈现、取消或退出均断开等待 |
| R-13 | 两种 | `unit/lexift_media/export::output::tests::failed_external_finalize_restores_permissions_then_retires` | 外部封尾失败先恢复权限再退役 |
| R-13 | 两种 | `unit/lexift_media/export::output::tests::cancellation_before_sync_does_not_leave_a_staging_file` | 同步前取消不遗留暂存文件 |
| R-13 | 两种 | `unit/lexift_recorder/service::start::tests::full_mailbox_never_installs_a_confirmation_or_loses_cancellation` | 控制队列已满时不安装无主确认，取消仍然有效 |
| R-14 | 两种 | `unit/lexift_recorder/session::tests::audio_configuration_is_serial_and_failed_changes_keep_the_confirmed_mode` | 音源配置串行，失败仍使用已确认的模式 |
| R-14 | 两种 | `unit/lexift_media/audio::tests::mono_stereo_and_surround_have_explicit_mapping` | 声道映射明确区分单声道、立体声与环绕声 |
| R-15 | 两种 | `unit/lexift_recorder/windows::audio_convert::tests::resampler_converts_pcm_float_and_surround_and_flushes_previous_audio` | 重采样转换 PCM、浮点和多声道，排空之前数据 |
| R-15 | 两种 | `unit/lexift_recorder/windows::audio_convert::tests::tail_extension_never_fills_a_lost_native_sample` | 扩展结尾不能补掉丢失的原始样本 |
| R-16 | 两种 | `unit/lexift_recorder/windows::audio_failure::tests::endpoint_errors_are_localizable_without_attaching_os_messages` | 设备错误可本地化且不附带系统错误原文 |
| R-16 | 两种 | `unit/lexift_media/audio::tests::timestamped_stream_is_continuous_bounded_and_rejects_lost_packets` | 时间戳流有界并拒绝缺失包 |
| R-17 | 两种 | `unit/lexift_recorder/windows::audio::tests::recording_clock_preserves_the_loopback_horizon_across_pause_and_resume` | 循环回录的有效时间范围跨暂停与继续保留 |
| R-17 | 两种 | `unit/lexift_media/audio::tests::ten_minute_device_drift_is_corrected_without_packet_deletion` | 十分钟设备时钟偏差的校正不删除音频包 |

## [录制预览与视频编辑](10-video-editor.md)

| 用例 | 特性 | 测试名 | 局部断言 |
| --- | --- | --- | --- |
| V-01 | 两种 | `unit/lexift_media_ui/interruption::tests::preview_and_toolbar_identify_the_same_logical_source_and_failure` | 预览和工具条使用相同来源身份及失败原因 |
| V-01 | 两种 | `unit/lexift_media_ui/render::recovery::tests::failed_preview_keeps_a_centered_retry_and_the_actionable_reason` | 预览失败保留居中的重试与可操作原因 |
| V-02 | 两种 | `unit/lexift_media_ui/render::graphics::tests::minimum_selection_keeps_grips_separate_and_the_center_open` | 最小选区下控制柄间隔和中心操作区域不冲突 |
| V-03 | 两种 | `unit/lexift_media/clock::tests::presentation_clock_lead_is_bounded_and_resume_cannot_move_media_backwards` | 呈现时钟超前量有限，恢复后媒体时间不倒退 |
| V-04 | 两种 | `unit/lexift_media_ui/interaction::tests::cursor_and_handles_keep_half_open_position` | 播放头和把手保持左含右不含的位置规则 |
| V-05 | 两种 | `unit/lexift_media/dialog::native::shell::tests::check_both_the_edit_and_the_item_before_accepting_a_save` | 只有成片和编辑版本都符合才能接受保存 |
| V-05 | 两种 | `unit/lexift_media/export::copy_tests::source_read_failure_is_distinct_from_destination_write_failure` | 区分来源读取失败和输出写入失败 |
| V-06 | 两种 | `unit/lexift_media/clock::tests::both_rates_keep_exact_long_duration_and_audio_boundaries` | 两档帧率的长片时长与音频边界保持精确 |
| V-07 | 两种 | `unit/lexift_media/timeline::tests::exact_frame_ranges_exclude_end_and_keep_long_clock_precision` | 逐帧范围排除结束点并保留长时钟精度 |
| V-08 | 两种 | `unit/lexift_media_ui/interaction::tests::crop_edges_move_reverse_drag_and_cancel` | 裁剪边缘移动、反向拖动和取消 |
| V-08 | 两种 | `unit/lexift_media_ui/interaction::tests::smallest_crop_still_has_a_move_target_when_the_preview_is_scaled_down` | 缩小预览时最小裁剪仍有移动命中区 |
| V-09 | 两种 | `unit/lexift_media/timeline::tests::speed_selects_monotonic_source_frames_and_retains_short_ranges` | 变速后来源帧序单调且极短区间不丢失 |
| V-10 | 两种 | `unit/lexift_media/audio::tests::independent_modes_and_fixed_half_gain_do_not_clip` | 音源模式及半增益不削波 |
| V-10 | 两种 | `unit/lexift_media_ui/presentation::tests::stale_reply_cannot_publish_a_new_speed_or_audio_setting` | 过期回执不能提交新倍速或音量 |
| V-10 | 两种 | `unit/lexift_media_ui/render::audio_tests::compact_export_audio_labels_distinguish_track_removal_from_missing_input` | 双语、宽窄窗口与读屏名称区分原声、半音量、已移除和源文件无音轨 |
| V-11 | 两种 | `unit/lexift_media/export::output::tests::cancellation_during_locked_publication_preserves_the_old_target` | 发布锁定期间取消会保留旧目标 |
| V-11 | 两种 | `unit/lexift_media/encoder::tests::live_recording_and_reencoding_have_separate_rate_budgets` | 录屏和二次编码的码率预算分别核对 |
| V-12 | 两种 | `unit/lexift_media/gif::tests::speed_applies_to_gif_limits_delays_and_source_identity` | 变速影响 GIF 限制、帧间隔和来源归属 |
| V-13 | 两种 | `unit/lexift_media/gif::palette::tests::exact_colors_survive_and_pattern_is_spatial_not_frame_relative` | 精确颜色保留，抖动图案固定在空间位置 |
| V-13 | 两种 | `unit/lexift_media/animate::tests::gif_budget_is_bounded_even_for_forged_dimensions` | 非法尺寸不能突破 GIF 内存预算 |
| V-14 | 两种 | `unit/lexift_media/dialog::native::tests::a_confirmation_cannot_approve_a_different_file_at_the_same_path` | 同一路径被替换后旧确认不再有效 |
| V-14 | 两种 | `unit/lexift_media/dialog::native::tests::restoring_mtime_after_an_in_place_edit_requires_new_consent` | 原地编辑后即使恢复修改时间也须重新确认 |
| V-15 | 全部 | `unit/lexift_media/preview::delay::tests::delayed_preview_cancellation_wins_over_release_and_expiry` | 延迟的预览工作取消后不能因等待结束而继续 |
| V-15 | 两种 | `unit/lexift_media/codec::lease::tests::abandoned_and_incomplete_seals_release_even_read_only_data` | 放弃或未完成的封尾会释放只读数据 |

## [命令、剪贴板、图片与截图历史](11-history.md)

| 用例 | 特性 | 测试名 | 局部断言 |
| --- | --- | --- | --- |
| H-01 | 两种 | `test/history/successful_ids_are_unique_ordered_and_bounded_across_restarts` | 成功命令跨重启保持去重、顺序和数量上限 |
| H-01 | 两种 | `test/history/metadata_only_schema_rejects_input_text_and_clear_does_not_reset_settings` | 仅元数据的表拒绝输入正文，清空后设置保持 |
| H-02 | 两种 | `unit/lexift_history/clipboard::tests::configuration_has_no_payload_or_implicit_opt_in` | 配置不含正文且不隐式开启 |
| H-02 | 两种 | `unit/lexift_history_native/tests::paused_is_not_permission_and_encrypted_records_survive_restart` | 暂停不产生授权，已加密条目可跨重启读取 |
| H-03 | 两种 | `unit/lexift_history/clipboard::tests::exact_duplicates_move_to_front_without_aliasing_recycled_rows` | 按完整文本区分精确重复，移至首位时不复用原行身份 |
| H-03 | 两种 | `unit/lexift_history/clipboard::tests::count_and_byte_limits_apply_independently_oldest_first` | 条数和字节上限独立生效，优先淘汰最旧项 |
| H-04 | 两种 | `unit/lexift_platform/clipboard::windows::tests::history_never_materializes_excluded_text_or_any_image` | 历史读取不提取已排除的文字或任何图像 |
| H-04 | 两种 | `unit/lexift_history_native/service::backlog::equal_user_and_temporary_text_is_filtered_by_sequence_before_deduplication` | 先按序号过滤临时复制，再进行文本去重 |
| H-05 | 两种 | `unit/lexift_history_native/service::backlog::a_slow_writer_drains_the_final_accepted_samples_on_shutdown` | 关闭时慢写入器排空已接受的末批样本 |
| H-05 | 两种 | `unit/lexift_history_native/tests::tampering_truncation_and_extra_bytes_require_an_explicit_clear` | 改写、截断或附加数据后需明确清除 |
| H-06 | 两种 | `unit/lexift_platform/native::popup::tests::passive_history_drag_uses_physical_deltas_and_clamps_each_side` | 无激活拖动使用物理位移并逐边限制 |
| H-06 | 两种 | `unit/lexift_history_ui/tests::pinning_controls_paste_dismissal_and_error_timer_does_not_escape_the_window` | 固定状态控制粘贴后是否关闭，错误定时器不跨窗口 |
| H-07 | 两种 | `unit/lexift_history_native/transfer::simulated::tests::copy_and_paste_have_distinct_single_use_side_effects` | 模拟复制与粘贴各自只有一次副作用 |
| H-07 | 两种 | `unit/lexift_history_native/transfer::simulated::tests::closure_during_the_publication_focus_check_disallows_the_write` | 核对焦点期间关闭会拒绝写入 |
| H-08 | 两种 | `unit/lexift_history_ui/tests::row_receipts_and_delete_confirmation_are_bound_to_entry_identity` | 单行反馈与删除确认绑定条目身份 |
| H-08 | 两种 | `unit/lexift_history_ui/tests::failed_mouse_copy_cannot_leave_enter_bound_to_delete` | 鼠标复制失败不能让回车触发删除 |
| H-09 | 两种 | `unit/lexift_history_native/tests::delayed_clear_refuses_a_newer_snapshot_and_accepts_a_fresh_confirmation` | 延迟的清空拒绝更新后的快照，重新确认可继续 |
| H-09 | 两种 | `unit/lexift_history_ui/tests::clear_needs_explicit_confirmation_and_the_same_snapshot_and_page` | 明确确认与原快照和所在页面绑定 |
| H-10 | 两种 | `unit/lexift_history_ui/tests::image_selection_tracks_origin_and_keyboard_actions_require_current_version` | 按来源跟踪图像选择，键盘动作须使用当前版本 |
| H-11 | 两种 | `unit/lexift_history_ui/tests::tall_history_previews_fit_above_the_toolbar_without_cropping` | 高图按比例适应工具条上方空间，不裁剪 |
| H-11 | 两种 | `unit/lexift_history_ui/tests::image_keyboard_navigation_can_still_activate_the_focused_action` | 键盘浏览图像后仍可触发焦点操作 |
| H-12 | 两种 | `unit/lexift_history/images::tests::a_delayed_clear_cannot_erase_new_successes_or_invalidate_newer_jobs` | 延迟的清除不删除新成功项或使新任务失效 |
| H-12 | 两种 | `unit/lexift_history_ui/tests::saving_history_uses_the_selected_version_and_failed_updates_stay_actionable` | 保存使用选中版本且写入失败可以处理 |
| H-13 | 两种 | `unit/lexift_history/images::tests::decorated_history_and_pin_reopen_exactly_once_and_release_the_desktop` | 带装饰的历史和贴图只展开一次并释放桌面 |
| H-13 | 两种 | `unit/lexift_history/images::tests::direct_output_and_editable_copy_survive_eviction_but_history_releases_its_ownership` | 淘汰前取得的直接输出和可编辑副本都保持可用 |
| H-14 | 两种 | `unit/lexift_history/images::tests::actual_byte_quota_rejects_a_large_allocation_without_losing_the_last_good_image` | 实际字节超额时不丢失上一张图 |
| H-14 | 两种 | `test/documents/history_and_pins_charge_shared_mask_buffers_once_even_with_distinct_wrappers` | 历史与贴图共用的遮罩缓冲只计一次 |
| H-15 | 两种 | `unit/lexift_history/captures::tests::all_mask_modes_keep_holes_and_deduplicate_only_consecutive_geometry` | 所有遮罩模式保留孔洞，只去重连续几何 |
| H-15 | 两种 | `unit/lexift_history/captures::tests::real_region_and_frame_budgets_count_spare_capacity_and_retire_independently` | 几何记录按实际保留容量计费并检查条数限制 |
| H-16 | 两种 | `unit/lexift_history/captures::tests::geometry_uses_the_live_layout_while_frames_retain_prior_pixels_and_occlusion` | 回放使用之前的像素与遮挡 |
| H-16 | 两种 | `unit/lexift_history/captures::tests::admission_keeps_independent_budgets_and_shared_pixels_release_on_eviction` | 冻结帧与选区使用独立容量，淘汰时释放共享资源 |

## [系统集成、共存与交付](12-system.md)

| 用例 | 特性 | 测试名 | 局部断言 |
| --- | --- | --- | --- |
| W-01 | 两种 | `unit/lexift_platform/native::identity::tests::data_root_never_resolves_to_the_legacy_directory` | 新版数据根不能解析到旧版目录 |
| W-01 | 两种 | `unit/lexift_platform/native::identity::tests::mutex_lease_is_released_and_test_namespace_is_bounded` | 互斥租约释放与有界测试命名空间 |
| W-02 | 两种 | `unit/lexift_platform/native::shell::tray::tests::callback_accepts_only_our_icon_and_consumes_a_mouse_anchor_once` | 只接收自身图标的回调，鼠标位置只消费一次 |
| W-03 | 两种 | `unit/lexift_panel/tray::tests::keys_wrap_skip_separators_and_dispatch_exactly_once` | 托盘方向键循环、跳过分隔符且只派发一次 |
| W-03 | 两种 | `unit/lexift_panel/tray::tests::repeated_initials_cycle_and_a_unique_label_runs` | 同首字母逐项遍历，唯一首字母直接执行 |
| W-04 | 两种 | `unit/lexift_platform/native::shell::icon::tests::validates_resource_boundaries_and_selects_nearest_larger_icon` | 图标资源边界与优先选择较大相邻尺寸，重建广播另验 |
| W-05 | 两种 | `unit/lexift_platform/native::shell::hotkey::tests::maps_every_canonical_key_and_rejects_aliases` | 规范热键映射到平台按键，别名不得误入注册 |
| W-05 | 两种 | `unit/lexift_commands/hotkey::tests::every_recordable_shortcut_round_trips` | 可录入快捷键逐项序列化并还原 |
| W-06 | 两种 | `unit/lexift_platform/feature_keys::windows::tests::rollback_conflict_and_cancel_never_consume_existing_key` | 注册冲突、回滚或取消不占用原有快捷键 |
| W-06 | 两种 | `unit/lexift_settings/shortcuts::tests::failed_save_retains_the_old_key_and_retryable_draft` | 写入失败保留原热键与可重试草稿 |
| W-07 | 两种 | `unit/lexift_platform/native::startup::tests::unicode_and_spaces_remain_one_executable_argument` | Unicode 和带空格路径仍为单一登录程序参数 |
| W-07 | 两种 | `unit/lexift_platform/native::startup::tests::untrusted_paths_cannot_add_a_login_argument` | 拒绝通过不可信路径添加登录参数 |
| W-08 | 两种 | `unit/lexift_platform/export::native::file::tests::long_unicode_paths_support_dialog_and_worker_publication_without_losing_the_original` | 长 Unicode 路径可使用对话框和后台写入，原文件保留 |
| W-08 | 两种 | `unit/lexift_platform/freeze::tests::physical_pixels_are_contiguous_across_mixed_dpi_and_white_across_gaps` | 不同缩放下物理像素连续，屏幕缺口填白 |
| W-09 | 两种 | `unit/lexift_platform/native::tests::roles_are_assigned_before_showing_and_do_not_own_the_window` | 在显示前指派窗口角色且不延长窗口所有权 |
| W-09 | 两种 | `unit/lexift_platform/native::tests::desktop_toolbar_mouse_actions_leave_keyboard_ownership_alone` | 桌面标注工具条的鼠标动作不转移键盘焦点 |
| W-10 | 两种 | `unit/lexift_platform/selection::monitor::tracking::tests::reset_and_different_child_do_not_seed_an_accidental_selection` | 划词跟踪重置或切换子窗口不制造选区 |
| W-10 | 两种 | `unit/lexift_platform/native::tests::switching_passthrough_retains_shell_and_composition_styles` | 鼠标穿透不移除 Shell 与窗口合成样式 |
| W-11 | 两种 | `unit/lexift_platform/clipboard::windows::publish_image::tests::dib_round_trip_matches_orientation_hidden_rgb_and_partial_transparency` | DIB 输出保留方向、隐藏颜色和部分透明度 |
| W-11 | 两种 | `unit/lexift_platform/clipboard::windows::tests::native_file_drop_bytes_round_trip_after_original_allocation_is_freed` | 原始分配释放后文件列表仍能还原 |
| W-11 | 两种 | `unit/lexift_platform/clipboard::windows::tests::private_copy_prepares_all_exclusions_before_any_credential_bytes` | 私密复制先准备全部排除标记才处理凭证字节 |
| W-12 | 两种 | `unit/lexift_platform/native::credentials::tests::target_and_errors_stay_in_the_application_namespace` | 凭证目标和错误限制在应用范围内 |
| W-12 | 两种 | `unit/lexift_translation/store::tests::credentials_are_scoped_rotated_and_never_serialized` | 敏感值不序列化，凭证引用按作用域切换 |
| W-13 | 两种 | `unit/lexift_platform/speech::policy::tests::explicit_language_never_inherits_an_unrelated_voice` | 显式语言不使用不相关的系统音色 |
| W-13 | 两种 | `unit/lexift_platform/links::tests::about_links_are_fixed_and_failures_are_retryable` | 关于页链接固定，打开失败后允许重试 |
| W-14 | 两种 | `unit/lexift_platform/native::tests::provider_cleanup_runs_once_at_destruction_not_at_borrow_end` | 原生无障碍提供程序在窗口销毁时只清理一次 |
| W-14 | 两种 | `unit/lexift_recorder/service::tests::only_the_active_reader_may_be_woken_on_release_or_shutdown` | 释放与退出只唤醒当前采集接收方 |
| W-15 | 两种 | `unit/lexift_deploy/files::tests::recovery::persist_file_saves_the_reserved_shortcut_in_the_isolated_fixture` | 在隔离测试位置保存预留的快捷方式 |
| W-16 | 两种 | `unit/lexift_deploy/tests::enforces_semantic_version_precedence_including_candidates` | 语义版本比较包含预发布候选的先后关系 |
| W-16 | 两种 | `unit/lexift_deploy/files::tests::locked_upgrade_keeps_the_installed_program_usable` | 升级遇文件锁时保留已安装程序可用性 |
| W-17 | 两种 | `unit/lexift_deploy/profile::tests::preserve_unlisted_content_legacy_and_user_media` | 保留不在清单中的内容、旧版和用户媒体 |
| W-17 | 两种 | `unit/lexift_deploy/profile::tests::unverified_recent_database_prevents_the_entire_explicit_purge` | 最近记录数据库未通过检查时整次清除被拒绝 |
| W-18 | 两种 | `unit/lexift_deploy/files::tests::unknown_files_survive_and_mismatched_hashes_stop_removal` | 保护未知文件，摘要不匹配时停止移除 |
| W-18 | 两种 | `unit/lexift_deploy/files::tests::registry_failure_rolls_back_removal_and_multiple_replacements` | 注册失败回滚移除和多份文件替换 |

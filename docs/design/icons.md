# Interface icons

Opal's interface uses Microsoft's [Fluent UI System Icons](https://github.com/microsoft/fluentui-system-icons)
(MIT licence). Bundle only the SVGs that are used, taken from Microsoft's
repository, and include its licence notice. Slint loads them with `@image-url`
and tints them with `colorize`, so one file serves light and dark themes.

Menu items are the exception: a `MenuItem`'s icon can't be tinted (and the
Mac draws it as it is in its native menus). `MenuIcons` in `ui/icons.slint`
picks a white copy from `icons/light/` while the interface is dark and a
dark grey (`#212121`) copy from `icons/dark/` while it is light. The copies
differ from Microsoft's only in their fill colour and their size: 48 pixels,
so they stay sharp when shrunk at any scale. Add one to each folder for each
icon a menu uses.

## Icons by purpose

Names are Microsoft's file names without the `ic_fluent_` prefix: the file
is `assets/<Icon Name>/SVG/ic_fluent_<name>.svg` upstream. A few may have
been renamed since; check each one when adding it.

The purposes are labels, not Opal command ids. When an Opal command gets an
icon, pick the matching purpose here unless a better icon fits. "Tint" is
the colour the icon is drawn in.

| Purpose | Icon | Tint |
|---|---|---|
| active | `accessibility_24_regular` |  |
| add | `add_circle_24_regular` |  |
| add_starburst | `add_starburst_24_regular` |  |
| address | `book_contacts_24_regular` |  |
| alert | `warning_24_regular` |  |
| arrow_collapse_vertical | `text_collapse_24_regular` |  |
| arrow_down | `arrow_down_24_regular` |  |
| arrow_expand_vertical | `text_expand_24_regular` |  |
| arrow_export | `arrow_export_24_regular` |  |
| arrow_import | `arrow_import_24_regular` |  |
| arrow_left | `arrow_left_24_regular` |  |
| arrow_right | `arrow_right_24_regular` |  |
| arrow_turn_left_up | `arrow_turn_left_up_20_regular` |  |
| arrow_up | `arrow_up_24_regular` |  |
| audio | `music_note_2_24_regular` |  |
| authentication | `warning_24_regular` | red |
| back | `previous_24_regular` |  |
| backspace | `dismiss_24_regular` |  |
| bible | `book_open_24_regular` |  |
| blank | `dismiss_circle_24_regular` |  |
| blank_theme | `image_24_regular` |  |
| bold | `text_bold_24_regular` |  |
| book | `book_open_24_regular` |  |
| border_all | `border_all_24_regular` |  |
| bottom | `chevron_double_down_16_regular` |  |
| box | `briefcase_24_regular` |  |
| cancel | `prohibited_24_regular` |  |
| clapperboard | `movies_and_tv_24_regular` |  |
| clear_formatting | `text_clear_formatting_24_regular` |  |
| clock | `clock_24_regular` |  |
| clone | `document_copy_24_regular` |  |
| close | `dismiss_circle_24_regular` |  |
| cloud_arrow_right | `cloud_arrow_right_24_regular` |  |
| cloud_library | `cloud_24_regular` |  |
| code | `code_24_regular` |  |
| copy | `copy_24_regular` |  |
| custom | `textbox_24_regular` |  |
| dashboard | `board_24_regular` |  |
| database | `database_24_regular` |  |
| default | `info_24_regular` |  |
| delete | `delete_24_regular` |  |
| desktop | `desktop_24_regular` |  |
| device_stream | `video_24_regular` |  |
| document_question_mark | `document_question_mark_24_regular` |  |
| donate | `money_24_regular` |  |
| download | `arrow_download_24_regular` |  |
| edit | `document_edit_24_regular` |  |
| email | `mail_24_regular` |  |
| eraser | `eraser_24_regular` |  |
| error | `error_circle_24_regular` | red |
| exception | `dismiss_circle_24_regular` |  |
| exit | `sign_out_24_regular` |  |
| eye | `eye_24_regular` |  |
| favourite | `star_24_regular` |  |
| fluent_folder | `folder_24_regular` |  |
| folder | `folder_24_regular` |  |
| folder_plus | `folder_add_24_regular` |  |
| go_to | `arrow_hook_down_right_24_regular` |  |
| group | `group_24_regular` |  |
| help | `question_circle_24_regular` |  |
| highlight | `highlight_24_regular` | The words' highlight, in the editing toolbar |
| image_plus | `image_multiple_24_regular` |  |
| inactive | `accessibility_24_regular` | lightGray |
| info | `info_24_regular` |  |
| italic | `text_italic_24_regular` |  |
| keyboard | `keyboard_24_regular` |  |
| library | `library_24_regular` |  |
| library_sync | `cloud_sync_24_regular` |  |
| light_bulb | `lightbulb_24_regular` |  |
| live | `projection_screen_24_regular` |  |
| live_black | `rectangle_landscape_24_regular` |  |
| live_desktop | `slide_hide_24_regular` |  |
| live_presentation | `slide_text_24_regular` |  |
| live_theme | `slide_eraser_24_regular` |  |
| lock | `lock_closed_24_regular` |  |
| loop | `arrow_counterclockwise_24_regular` |  |
| manual | `hat_graduation_24_regular` |  |
| media | `video_clip_24_regular` |  |
| minus | `subtract_circle_24_regular` |  |
| mode_setup | `drafts_24_regular` |  |
| move_down | `arrow_down_24_regular` |  |
| move_end | `arrow_download_24_regular` |  |
| move_start | `arrow_upload_24_regular` |  |
| move_up | `arrow_up_24_regular` |  |
| music | `music_note_2_24_regular` |  |
| network_stream | `network_check_24_regular` |  |
| new | `document_add_24_regular` |  |
| new_group | `folder_24_regular` |  |
| notes | `comment_note_24_regular` |  |
| obs_studio | `record_24_regular` |  |
| open | `folder_open_24_regular` |  |
| palette | `color_24_regular` |  |
| pause | `pause_24_regular` |  |
| pdf | `document_pdf_24_regular` |  |
| picture | `image_24_regular` |  |
| planning_center | `cloud_arrow_down_24_regular` |  |
| play | `play_24_regular` |  |
| play_slides | `slide_play_24_regular` |  |
| player | `tablet_24_regular` |  |
| plug_disconnected | `plug_disconnected_24_regular` |  |
| plugin_list | `puzzle_piece_24_regular` |  |
| plus | `add_24_regular` |  |
| presentation | `slide_content_24_regular` |  |
| preview | `laptop_24_regular` |  |
| print | `print_24_regular` |  |
| projector_connect | `plug_connected_24_regular` |  |
| projector_disconnect | `plug_disconnected_24_regular` | lightGray |
| projector_hdmi | `port_hdmi_24_regular` |  |
| projector_select_connect | `plug_connected_24_regular` | green |
| projector_select_disconnect | `plug_disconnected_24_regular` | red |
| redo | `arrow_redo_24_regular` |  |
| refresh | `arrow_clockwise_24_regular` |  |
| remote | `cast_24_regular` |  |
| remove_formatting | `text_grammar_dismiss_24_regular` |  |
| repeat | `arrow_repeat_all_24_regular` |  |
| save | `save_24_regular` |  |
| save_plus | `save_edit_24_regular` |  |
| search | `search_24_regular` |  |
| search_ccli | `number_symbol_24_regular` |  |
| search_comb | `text_column_two_24_regular` |  |
| search_lyrics | `document_search_24_regular` |  |
| search_minus | `zoom_out_24_regular` |  |
| search_plus | `zoom_in_24_regular` |  |
| search_ref | `book_search_24_regular` |  |
| search_text | `text_field_24_regular` |  |
| select_all | `select_all_on_24_regular` |  |
| select_none | `checkbox_unchecked_24_regular` |  |
| settings | `settings_24_regular` |  |
| shortcuts | `wrench_24_regular` |  |
| skip_next | `next_24_regular` |  |
| slide_text | `slide_text_24_regular` |  |
| slide_text_person | `slide_text_person_24_regular` |  |
| slide_text_sparkle | `slide_text_sparkle_24_regular` |  |
| song_usage | `slide_record_24_regular` |  |
| song_usage_active | `slide_record_24_regular` |  |
| song_usage_inactive | `slide_record_24_regular` |  |
| sort | `arrow_sort_24_regular` |  |
| square | `square_24_regular` |  |
| stop | `record_stop_24_regular` |  |
| subscript | `text_subscript_24_regular` |  |
| superscript | `text_superscript_24_regular` |  |
| sync | `arrow_sync_24_regular` |  |
| tab | `tab_24_regular` |  |
| text | `document_text_24_regular` |  |
| text_color | `text_color_24_regular` |  |
| theme | `paint_brush_24_regular` |  |
| time | `history_24_regular` |  |
| top | `chevron_double_up_16_regular` |  |
| transition | `slide_transition_24_regular` |  |
| translation | `translate_24_regular` |  |
| underline | `text_underline_24_regular` |  |
| undo | `arrow_undo_24_regular` |  |
| upload | `arrow_upload_24_regular` |  |
| uppercase | `text_case_uppercase_24_regular` |  |
| user | `person_24_regular` |  |
| usermo | `person_add_24_regular` |  |
| users | `people_24_regular` |  |
| video | `video_clip_24_regular` |  |
| view_grid | `grid_24_regular` |  |
| view_list | `apps_list_24_regular` |  |
| volume_high | `speaker_2_24_regular` |  |
| volume_off | `speaker_off_24_regular` |  |
| volunteer | `people_24_regular` |  |
| web | `globe_24_regular` |  |

These are also used directly, mostly in the slide editor:

| Purpose | Icon |
|---|---|
| Align left | `align_left_24_regular` |
| Reset | `arrow_reset_24_regular` |
| Error (fallback for a missing icon, tinted red) | `error_circle_24_regular` |
| Flip horizontally / vertically | `flip_horizontal_24_regular`, `flip_vertical_24_regular` |
| Layers | `layer_24_regular` |
| Menu | `line_horizontal_3_24_regular` |
| Properties side panel | `panel_right_24_regular` |
| Play with effects | `play_circle_sparkle_24_regular` |
| Shapes | `shapes_24_regular` |

## More icons

| Purpose | Icon |
|---|---|
| Crash dialog, after its heading | `emoji_sad_24_filled` |
| Add a section, in the song editor’s Insert tab | `tag_add_24_regular` |
| Spelling, in the editor’s Review tab | `text_proofing_tools_24_regular` |
| Paragraph flyout, in the editor’s Insert tab | `text_paragraph_24_regular` |
| Automatic numbering, ticked in the Section menu | `checkmark_24_regular` |
| Rescan library, in Settings › Libraries | `arrow_clockwise_24_regular` |
| A slide that plays animations on a click, on its thumbnail | `cursor_click_24_regular` |
| User guide window’s Back and Forward | `arrow_left_24_regular`, `arrow_right_24_regular` |
| Preview sound output, in the status bar | `desktop_speaker_24_regular` |
| History, at the foot of the editor’s pages and in the library’s menu | `history_24_regular` |
| Compare with current, on the History page | `split_vertical_24_regular` |
| SongSelect’s Lyrics tab, Export menu and Download button, in its window’s hint | `chat_24_regular`, `share_ios_24_regular`, `arrow_download_24_regular` |

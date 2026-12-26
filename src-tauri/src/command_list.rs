// Shared by build.rs, which turns each entry into a permission, and by the capability test.
&[
    "app_info", "settings_get", "settings_set", "config_export", "config_import",
    "network_state", "networks_list", "network_rename", "range_check", "range_add", "range_toggle", "range_delete", "onboard",
    "discovery_start", "discovery_history", "job_cancel", "tasks_list",
    "devices_list", "device_get", "device_add", "device_update", "device_delete", "device_merge", "device_reach", "devices_recognize_all",
    "device_open_ssh", "device_open_web",
    "groups_list", "group_save", "group_delete",
    "topology_get", "topology_save_positions", "topology_reset", "topology_link_add", "topology_link_delete", "topology_export",
    "monitors_list", "monitor_save", "monitor_delete", "monitor_toggle", "monitor_test", "monitor_series", "outages_list",
    "bandwidth_live", "bandwidth_history", "bandwidth_usage",
    "connectivity_get", "connectivity_check", "connectivity_history", "public_ip",
    "diag_ping", "diag_trace", "diag_dns", "diag_tcp", "diag_ports",
    "events_list", "events_clear", "notifications_list", "notification_test",
    "integrations_list", "integration_save", "integration_delete", "integration_sync", "integration_traffic",
    "report_export", "db_info", "db_backup", "db_restore", "db_cleanup",
]

/*
 * Online Accounts & Cloud Drives Panel for Control Center 7.8.1
 * Zero-GOA-dependency native GTK3 + GIO/GVFS account manager synced live
 * with Files via ~/.config/unity-7.8/online-accounts.ini
 */

#include <config.h>
#include <string.h>
#include <gtk/gtk.h>
#include <gio/gio.h>
#include "cc-online-accounts-panel.h"

struct _CcGoaPanel
{
  CcPanel parent_instance;
  GtkListBox *accounts_list;
  GtkLabel *detail_title;
  GtkLabel *detail_provider;
  GtkLabel *detail_uri;
  GtkSwitch *detail_files_switch;
  GtkLabel *status_label;
  GtkWidget *detail_box;
  GtkWidget *empty_label;
  gchar *selected_group;
  gchar *cfg_path;
  gboolean updating_ui;
};

G_DEFINE_DYNAMIC_TYPE (CcGoaPanel, cc_goa_panel, CC_TYPE_PANEL)

typedef struct {
  const char *id;
  const char *label;
  const char *icon;
  const char *placeholder;
  const char *hint;
} ProviderDef;

static const ProviderDef PROVIDERS[] = {
  { "nextcloud", "Nextcloud / OwnCloud (WebDAV)", "folder-remote",
    "davs://user@cloud.example.com/remote.php/dav/files/user/",
    "Enter your Nextcloud or OwnCloud WebDAV URL" },
  { "google", "Google Drive", "folder-remote",
    "google-drive://user@gmail.com/",
    "Enter google-drive://your-email@gmail.com/ or WebDAV/rclone endpoint" },
  { "onedrive", "Microsoft OneDrive", "folder-remote",
    "onedrive://user@outlook.com/",
    "Uses system GVFS OneDrive backend (gvfsd-onedrive)" },
  { "webdav", "WebDAV / Cloud Storage", "folder-remote",
    "davs://host.example.com/dav/",
    "Any HTTPS WebDAV cloud drive (Box, pCloud, Koofr, etc.)" },
  { "sftp", "SSH / SFTP Server", "network-server",
    "sftp://user@host/home/user",
    "Secure remote file access over SSH" },
  { "smb", "Network Share (SMB / Samba)", "network-workgroup",
    "smb://server/share",
    "LAN file server or NAS share" },
  { "ftp", "FTP / FTPS Server", "network-server",
    "ftp://user@host/",
    "Standard FTP server" },
};

static const ProviderDef *
find_provider (const char *id)
{
  for (gsize i = 0; i < G_N_ELEMENTS (PROVIDERS); i++) {
    if (g_strcmp0 (PROVIDERS[i].id, id) == 0)
      return &PROVIDERS[i];
  }
  return &PROVIDERS[0];
}

static GKeyFile *
load_accounts_kf (CcGoaPanel *self)
{
  GKeyFile *kf = g_key_file_new ();
  if (g_file_test (self->cfg_path, G_FILE_TEST_IS_REGULAR)) {
    g_key_file_load_from_file (kf, self->cfg_path, G_KEY_FILE_NONE, NULL);
  }
  return kf;
}

static void
save_accounts_kf (CcGoaPanel *self, GKeyFile *kf)
{
  g_autofree gchar *dir = g_path_get_dirname (self->cfg_path);
  g_mkdir_with_parents (dir, 0755);
  g_key_file_save_to_file (kf, self->cfg_path, NULL);
}

static void
refresh_details (CcGoaPanel *self)
{
  self->updating_ui = TRUE;
  if (self->selected_group == NULL) {
    gtk_widget_hide (self->detail_box);
    gtk_widget_show (self->empty_label);
    self->updating_ui = FALSE;
    return;
  }

  GKeyFile *kf = load_accounts_kf (self);
  if (!g_key_file_has_group (kf, self->selected_group)) {
    g_key_file_free (kf);
    g_clear_pointer (&self->selected_group, g_free);
    gtk_widget_hide (self->detail_box);
    gtk_widget_show (self->empty_label);
    self->updating_ui = FALSE;
    return;
  }

  g_autofree gchar *name = g_key_file_get_string (kf, self->selected_group, "Name", NULL);
  g_autofree gchar *prov = g_key_file_get_string (kf, self->selected_group, "Provider", NULL);
  g_autofree gchar *uri  = g_key_file_get_string (kf, self->selected_group, "Uri", NULL);
  gboolean files_en = TRUE;
  if (g_key_file_has_key (kf, self->selected_group, "FilesEnabled", NULL))
    files_en = g_key_file_get_boolean (kf, self->selected_group, "FilesEnabled", NULL);

  const ProviderDef *pd = find_provider (prov);
  g_autofree gchar *markup = g_markup_printf_escaped ("<span size='large' weight='bold'>%s</span>",
                                                       name ? name : self->selected_group);
  gtk_label_set_markup (self->detail_title, markup);
  gtk_label_set_text (self->detail_provider, pd->label);
  gtk_label_set_text (self->detail_uri, uri ? uri : "");
  gtk_switch_set_active (self->detail_files_switch, files_en);

  gtk_widget_hide (self->empty_label);
  gtk_widget_show_all (self->detail_box);

  g_key_file_free (kf);
  self->updating_ui = FALSE;
}

static void
populate_list (CcGoaPanel *self)
{
  GList *children = gtk_container_get_children (GTK_CONTAINER (self->accounts_list));
  for (GList *l = children; l != NULL; l = l->next)
    gtk_widget_destroy (GTK_WIDGET (l->data));
  g_list_free (children);

  GKeyFile *kf = load_accounts_kf (self);
  gsize n_groups = 0;
  gchar **groups = g_key_file_get_groups (kf, &n_groups);

  GtkListBoxRow *first_row = NULL;
  GtkListBoxRow *match_row = NULL;

  for (gsize i = 0; i < n_groups; i++) {
    const char *grp = groups[i];
    g_autofree gchar *name = g_key_file_get_string (kf, grp, "Name", NULL);
    g_autofree gchar *prov = g_key_file_get_string (kf, grp, "Provider", NULL);
    const ProviderDef *pd = find_provider (prov);

    GtkWidget *row = gtk_list_box_row_new ();
    g_object_set_data_full (G_OBJECT (row), "acct-group", g_strdup (grp), g_free);

    GtkWidget *hbox = gtk_box_new (GTK_ORIENTATION_HORIZONTAL, 8);
    gtk_container_set_border_width (GTK_CONTAINER (hbox), 8);
    GtkWidget *img = gtk_image_new_from_icon_name (pd->icon, GTK_ICON_SIZE_LARGE_TOOLBAR);
    GtkWidget *vbox = gtk_box_new (GTK_ORIENTATION_VERTICAL, 2);
    GtkWidget *lbl_name = gtk_label_new (name ? name : grp);
    gtk_widget_set_halign (lbl_name, GTK_ALIGN_START);
    GtkWidget *lbl_prov = gtk_label_new (pd->label);
    gtk_widget_set_halign (lbl_prov, GTK_ALIGN_START);
    gtk_style_context_add_class (gtk_widget_get_style_context (lbl_prov), "dim-label");

    gtk_box_pack_start (GTK_BOX (vbox), lbl_name, FALSE, FALSE, 0);
    gtk_box_pack_start (GTK_BOX (vbox), lbl_prov, FALSE, FALSE, 0);
    gtk_box_pack_start (GTK_BOX (hbox), img, FALSE, FALSE, 0);
    gtk_box_pack_start (GTK_BOX (hbox), vbox, TRUE, TRUE, 0);
    gtk_container_add (GTK_CONTAINER (row), hbox);
    gtk_widget_show_all (row);
    gtk_list_box_insert (self->accounts_list, row, -1);

    if (first_row == NULL) first_row = GTK_LIST_BOX_ROW (row);
    if (self->selected_group && g_strcmp0 (self->selected_group, grp) == 0)
      match_row = GTK_LIST_BOX_ROW (row);
  }

  g_strfreev (groups);
  g_key_file_free (kf);

  if (match_row)
    gtk_list_box_select_row (self->accounts_list, match_row);
  else if (first_row)
    gtk_list_box_select_row (self->accounts_list, first_row);
  else {
    g_clear_pointer (&self->selected_group, g_free);
    refresh_details (self);
  }
}

static void
on_row_selected (GtkListBox *box, GtkListBoxRow *row, CcGoaPanel *self)
{
  g_clear_pointer (&self->selected_group, g_free);
  if (row != NULL) {
    const char *grp = g_object_get_data (G_OBJECT (row), "acct-group");
    if (grp) self->selected_group = g_strdup (grp);
  }
  refresh_details (self);
}

static void
on_files_switch_toggled (GtkSwitch *sw, GParamSpec *pspec, CcGoaPanel *self)
{
  if (self->updating_ui || self->selected_group == NULL) return;
  GKeyFile *kf = load_accounts_kf (self);
  g_key_file_set_boolean (kf, self->selected_group, "FilesEnabled", gtk_switch_get_active (sw));
  save_accounts_kf (self, kf);
  g_key_file_free (kf);
  gtk_label_set_text (self->status_label, "Synced with Files sidebar.");
}

static void
on_mount_clicked (GtkButton *btn, CcGoaPanel *self)
{
  if (self->selected_group == NULL) return;
  GKeyFile *kf = load_accounts_kf (self);
  g_autofree gchar *uri = g_key_file_get_string (kf, self->selected_group, "Uri", NULL);
  g_key_file_free (kf);
  if (!uri || !*uri) return;

  gchar *argv[] = { "gio", "mount", uri, NULL };
  g_spawn_async (NULL, argv, NULL, G_SPAWN_SEARCH_PATH, NULL, NULL, NULL, NULL);
  gtk_label_set_text (self->status_label, "Mounting account drive via GVFS…");
}

static void
on_open_files_clicked (GtkButton *btn, CcGoaPanel *self)
{
  if (self->selected_group == NULL) return;
  GKeyFile *kf = load_accounts_kf (self);
  g_autofree gchar *uri = g_key_file_get_string (kf, self->selected_group, "Uri", NULL);
  g_key_file_free (kf);
  if (!uri || !*uri) return;

  gchar *argv[] = { "/opt/unity-7.8/bin/unity-files", uri, NULL };
  g_spawn_async (NULL, argv, NULL, G_SPAWN_SEARCH_PATH, NULL, NULL, NULL, NULL);
}

static void
on_remove_clicked (GtkButton *btn, CcGoaPanel *self)
{
  if (self->selected_group == NULL) return;
  GKeyFile *kf = load_accounts_kf (self);
  g_key_file_remove_group (kf, self->selected_group, NULL);
  save_accounts_kf (self, kf);
  g_key_file_free (kf);
  g_clear_pointer (&self->selected_group, g_free);
  populate_list (self);
  gtk_label_set_text (self->status_label, "Account removed.");
}

static void
on_provider_combo_changed (GtkComboBoxText *cb, gpointer user_data)
{
  GtkEntry *ent_uri = GTK_ENTRY (user_data);
  const char *pid = gtk_combo_box_get_active_id (GTK_COMBO_BOX (cb));
  const ProviderDef *pd = find_provider (pid);
  gtk_entry_set_placeholder_text (ent_uri, pd->placeholder);
}

static void
on_add_clicked (GtkButton *btn, CcGoaPanel *self)
{
  GtkWidget *toplevel = gtk_widget_get_toplevel (GTK_WIDGET (self));
  GtkWidget *dlg = gtk_dialog_new_with_buttons (
      "Add Online Account / Cloud Drive",
      GTK_IS_WINDOW (toplevel) ? GTK_WINDOW (toplevel) : NULL,
      GTK_DIALOG_MODAL | GTK_DIALOG_DESTROY_WITH_PARENT,
      "_Cancel", GTK_RESPONSE_CANCEL,
      "_Add Account", GTK_RESPONSE_ACCEPT,
      NULL);
  gtk_window_set_default_size (GTK_WINDOW (dlg), 460, -1);

  GtkWidget *area = gtk_dialog_get_content_area (GTK_DIALOG (dlg));
  gtk_container_set_border_width (GTK_CONTAINER (area), 14);
  gtk_box_set_spacing (GTK_BOX (area), 10);

  GtkWidget *grid = gtk_grid_new ();
  gtk_grid_set_row_spacing (GTK_GRID (grid), 8);
  gtk_grid_set_column_spacing (GTK_GRID (grid), 10);

  GtkWidget *l1 = gtk_label_new ("Provider:");
  gtk_widget_set_halign (l1, GTK_ALIGN_START);
  GtkWidget *cb = gtk_combo_box_text_new ();
  for (gsize i = 0; i < G_N_ELEMENTS (PROVIDERS); i++) {
    gtk_combo_box_text_append (GTK_COMBO_BOX_TEXT (cb), PROVIDERS[i].id, PROVIDERS[i].label);
  }
  gtk_combo_box_set_active (GTK_COMBO_BOX (cb), 0);
  gtk_widget_set_hexpand (cb, TRUE);

  GtkWidget *l2 = gtk_label_new ("Account Name:");
  gtk_widget_set_halign (l2, GTK_ALIGN_START);
  GtkWidget *ent_name = gtk_entry_new ();
  gtk_entry_set_placeholder_text (GTK_ENTRY (ent_name), "e.g. Personal Cloud");
  gtk_widget_set_hexpand (ent_name, TRUE);

  GtkWidget *l3 = gtk_label_new ("Server / Drive URI:");
  gtk_widget_set_halign (l3, GTK_ALIGN_START);
  GtkWidget *ent_uri = gtk_entry_new ();
  gtk_entry_set_placeholder_text (GTK_ENTRY (ent_uri), PROVIDERS[0].placeholder);
  gtk_widget_set_hexpand (ent_uri, TRUE);

  g_signal_connect (cb, "changed", G_CALLBACK (on_provider_combo_changed), ent_uri);

  gtk_grid_attach (GTK_GRID (grid), l1, 0, 0, 1, 1);
  gtk_grid_attach (GTK_GRID (grid), cb, 1, 0, 1, 1);
  gtk_grid_attach (GTK_GRID (grid), l2, 0, 1, 1, 1);
  gtk_grid_attach (GTK_GRID (grid), ent_name, 1, 1, 1, 1);
  gtk_grid_attach (GTK_GRID (grid), l3, 0, 2, 1, 1);
  gtk_grid_attach (GTK_GRID (grid), ent_uri, 1, 2, 1, 1);

  GtkWidget *hint = gtk_label_new ("Credentials are prompted securely by GVFS/Keyring when mounting — no plaintext passwords are stored.");
  gtk_label_set_line_wrap (GTK_LABEL (hint), TRUE);
  gtk_widget_set_halign (hint, GTK_ALIGN_START);
  gtk_style_context_add_class (gtk_widget_get_style_context (hint), "dim-label");

  gtk_box_pack_start (GTK_BOX (area), grid, FALSE, FALSE, 0);
  gtk_box_pack_start (GTK_BOX (area), hint, FALSE, FALSE, 0);
  gtk_widget_show_all (dlg);

  if (gtk_dialog_run (GTK_DIALOG (dlg)) == GTK_RESPONSE_ACCEPT) {
    const char *pid = gtk_combo_box_get_active_id (GTK_COMBO_BOX (cb));
    const char *name = gtk_entry_get_text (GTK_ENTRY (ent_name));
    const char *uri = gtk_entry_get_text (GTK_ENTRY (ent_uri));
    if (uri && *uri) {
      g_autofree gchar *grp = g_strdup_printf ("account-%" G_GINT64_FORMAT, g_get_real_time ());
      GKeyFile *kf = load_accounts_kf (self);
      g_key_file_set_string (kf, grp, "Name", (name && *name) ? name : find_provider (pid)->label);
      g_key_file_set_string (kf, grp, "Provider", pid ? pid : "webdav");
      g_key_file_set_string (kf, grp, "Uri", uri);
      g_key_file_set_boolean (kf, grp, "FilesEnabled", TRUE);
      save_accounts_kf (self, kf);
      g_key_file_free (kf);

      g_free (self->selected_group);
      self->selected_group = g_strdup (grp);
      populate_list (self);
      gtk_label_set_text (self->status_label, "Account added and synced to Files!");
    }
  }
  gtk_widget_destroy (dlg);
}

static void
cc_goa_panel_init (CcGoaPanel *self)
{
  self->cfg_path = g_build_filename (g_get_user_config_dir (), "unity-7.8", "online-accounts.ini", NULL);

  GtkWidget *root = gtk_box_new (GTK_ORIENTATION_HORIZONTAL, 12);
  gtk_container_set_border_width (GTK_CONTAINER (root), 14);

  /* Left Pane: Accounts list + Add/Remove toolbar */
  GtkWidget *left = gtk_box_new (GTK_ORIENTATION_VERTICAL, 6);
  gtk_widget_set_size_request (left, 250, -1);

  GtkWidget *sw = gtk_scrolled_window_new (NULL, NULL);
  gtk_scrolled_window_set_shadow_type (GTK_SCROLLED_WINDOW (sw), GTK_SHADOW_IN);
  self->accounts_list = GTK_LIST_BOX (gtk_list_box_new ());
  g_signal_connect (self->accounts_list, "row-selected", G_CALLBACK (on_row_selected), self);
  gtk_container_add (GTK_CONTAINER (sw), GTK_WIDGET (self->accounts_list));
  gtk_box_pack_start (GTK_BOX (left), sw, TRUE, TRUE, 0);

  GtkWidget *btn_bar = gtk_box_new (GTK_ORIENTATION_HORIZONTAL, 6);
  GtkWidget *btn_add = gtk_button_new_with_label ("+ Add Account");
  GtkWidget *btn_rem = gtk_button_new_with_label ("Remove");
  g_signal_connect (btn_add, "clicked", G_CALLBACK (on_add_clicked), self);
  g_signal_connect (btn_rem, "clicked", G_CALLBACK (on_remove_clicked), self);
  gtk_box_pack_start (GTK_BOX (btn_bar), btn_add, TRUE, TRUE, 0);
  gtk_box_pack_end (GTK_BOX (btn_bar), btn_rem, FALSE, FALSE, 0);
  gtk_box_pack_start (GTK_BOX (left), btn_bar, FALSE, FALSE, 0);

  /* Right Pane: Account details & Files sync */
  GtkWidget *right = gtk_box_new (GTK_ORIENTATION_VERTICAL, 10);
  gtk_widget_set_hexpand (right, TRUE);

  self->empty_label = gtk_label_new ("Connect Nextcloud, Google Drive, OneDrive, WebDAV, SFTP, or SMB accounts.\nConnected drives appear automatically in the Files sidebar.");
  gtk_label_set_justify (GTK_LABEL (self->empty_label), GTK_JUSTIFY_CENTER);
  gtk_style_context_add_class (gtk_widget_get_style_context (self->empty_label), "dim-label");
  gtk_box_pack_start (GTK_BOX (right), self->empty_label, TRUE, TRUE, 0);

  self->detail_box = gtk_box_new (GTK_ORIENTATION_VERTICAL, 10);
  self->detail_title = GTK_LABEL (gtk_label_new (""));
  gtk_widget_set_halign (GTK_WIDGET (self->detail_title), GTK_ALIGN_START);
  self->detail_provider = GTK_LABEL (gtk_label_new (""));
  gtk_widget_set_halign (GTK_WIDGET (self->detail_provider), GTK_ALIGN_START);
  self->detail_uri = GTK_LABEL (gtk_label_new (""));
  gtk_widget_set_halign (GTK_WIDGET (self->detail_uri), GTK_ALIGN_START);
  gtk_label_set_selectable (self->detail_uri, TRUE);

  GtkWidget *row_sync = gtk_box_new (GTK_ORIENTATION_HORIZONTAL, 10);
  GtkWidget *lbl_sync = gtk_label_new ("Show Drive in Files Sidebar");
  gtk_widget_set_halign (lbl_sync, GTK_ALIGN_START);
  self->detail_files_switch = GTK_SWITCH (gtk_switch_new ());
  g_signal_connect (self->detail_files_switch, "notify::active", G_CALLBACK (on_files_switch_toggled), self);
  gtk_box_pack_start (GTK_BOX (row_sync), lbl_sync, TRUE, TRUE, 0);
  gtk_box_pack_end (GTK_BOX (row_sync), GTK_WIDGET (self->detail_files_switch), FALSE, FALSE, 0);

  GtkWidget *act_box = gtk_box_new (GTK_ORIENTATION_HORIZONTAL, 8);
  GtkWidget *btn_mount = gtk_button_new_with_label ("Mount / Sync Now");
  GtkWidget *btn_open = gtk_button_new_with_label ("Open Drive in Files");
  g_signal_connect (btn_mount, "clicked", G_CALLBACK (on_mount_clicked), self);
  g_signal_connect (btn_open, "clicked", G_CALLBACK (on_open_files_clicked), self);
  gtk_box_pack_start (GTK_BOX (act_box), btn_mount, FALSE, FALSE, 0);
  gtk_box_pack_start (GTK_BOX (act_box), btn_open, FALSE, FALSE, 0);

  self->status_label = GTK_LABEL (gtk_label_new (""));
  gtk_widget_set_halign (GTK_WIDGET (self->status_label), GTK_ALIGN_START);

  gtk_box_pack_start (GTK_BOX (self->detail_box), GTK_WIDGET (self->detail_title), FALSE, FALSE, 0);
  gtk_box_pack_start (GTK_BOX (self->detail_box), GTK_WIDGET (self->detail_provider), FALSE, FALSE, 0);
  gtk_box_pack_start (GTK_BOX (self->detail_box), GTK_WIDGET (self->detail_uri), FALSE, FALSE, 0);
  gtk_box_pack_start (GTK_BOX (self->detail_box), gtk_separator_new (GTK_ORIENTATION_HORIZONTAL), FALSE, FALSE, 4);
  gtk_box_pack_start (GTK_BOX (self->detail_box), row_sync, FALSE, FALSE, 0);
  gtk_box_pack_start (GTK_BOX (self->detail_box), act_box, FALSE, FALSE, 6);
  gtk_box_pack_start (GTK_BOX (self->detail_box), GTK_WIDGET (self->status_label), FALSE, FALSE, 0);
  gtk_box_pack_start (GTK_BOX (right), self->detail_box, TRUE, TRUE, 0);

  gtk_box_pack_start (GTK_BOX (root), left, FALSE, FALSE, 0);
  gtk_box_pack_start (GTK_BOX (root), gtk_separator_new (GTK_ORIENTATION_VERTICAL), FALSE, FALSE, 0);
  gtk_box_pack_start (GTK_BOX (root), right, TRUE, TRUE, 0);

  gtk_container_add (GTK_CONTAINER (self), root);
  gtk_widget_show_all (root);
  populate_list (self);
}

static void
cc_goa_panel_finalize (GObject *object)
{
  CcGoaPanel *self = CC_GOA_PANEL (object);
  g_clear_pointer (&self->selected_group, g_free);
  g_clear_pointer (&self->cfg_path, g_free);
  G_OBJECT_CLASS (cc_goa_panel_parent_class)->finalize (object);
}

static void
cc_goa_panel_class_init (CcGoaPanelClass *klass)
{
  GObjectClass *object_class = G_OBJECT_CLASS (klass);
  object_class->finalize = cc_goa_panel_finalize;
}

static void
cc_goa_panel_class_finalize (CcGoaPanelClass *klass)
{
}

void
cc_goa_panel_register (GIOModule *module)
{
  cc_goa_panel_register_type (G_TYPE_MODULE (module));
  g_io_extension_point_implement (CC_SHELL_PANEL_EXTENSION_POINT,
                                  CC_TYPE_GOA_PANEL,
                                  "online-accounts",
                                  0);
}

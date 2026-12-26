#define _GNU_SOURCE
#include <dlfcn.h>
#include <gio/gio.h>
#include <pthread.h>
#include <stdlib.h>
#include <string.h>

/*
 * Unity 7 Legacy Home Scope Category Hierarchy Shim
 * Loaded exclusively by unity-legacy-scope-home.service via LD_PRELOAD.
 * Enforces deterministic Home Dash ordering:
 *   1. Local Programs (applications.scope) & Local Files (files.scope)
 *   2. Wikipedia / Reference (reference.scope) — when wiki results exist
 *   3. Pictures (photos.scope)
 *   4. News (news.scope)
 *   5. Rest (AI Chat, Weather, Videos, Music, Shopping, Books, Recipes, ...)
 */

static const char *PRIORITY_ORDER[] = {
    "applications.scope",
    "files.scope",
    "reference.scope",
    "photos.scope",
    "news.scope",
    "chat.scope",
    "weather.scope",
    "video.scope",
    "music.scope",
    "more_suggestions.scope",
    "books.scope",
    "recipes.scope",
    NULL
};

#define MAX_HOME_CATS 64

static pthread_mutex_t g_lock = PTHREAD_MUTEX_INITIALIZER;
static void *g_home_cat_set = NULL;
static char *g_home_cat_ids[MAX_HOME_CATS];
static guint g_home_cat_count = 0;

typedef void (*fn_cat_set_add)(void *self, void *cat);
typedef const char *(*fn_cat_get_id)(void *cat);
typedef gboolean (*fn_emit_signal)(
    GDBusConnection *connection,
    const gchar *destination_bus_name,
    const gchar *object_path,
    const gchar *interface_name,
    const gchar *signal_name,
    GVariant *parameters,
    GError **error
);

static int priority_rank_for_index(guint idx) {
    if (idx >= g_home_cat_count || !g_home_cat_ids[idx]) {
        return 1000 + (int)idx;
    }
    const char *id = g_home_cat_ids[idx];
    for (int i = 0; PRIORITY_ORDER[i] != NULL; i++) {
        if (strcmp(id, PRIORITY_ORDER[i]) == 0) {
            return i;
        }
    }
    return 100 + (int)idx;
}

void unity_category_set_add(void *self, void *cat) {
    static fn_cat_set_add real_add = NULL;
    static fn_cat_get_id real_get_id = NULL;
    if (!real_add) {
        real_add = (fn_cat_set_add)dlsym(RTLD_NEXT, "unity_category_set_add");
    }
    if (!real_get_id) {
        real_get_id = (fn_cat_get_id)dlsym(RTLD_DEFAULT, "unity_category_get_id");
    }

    if (real_get_id && cat) {
        const char *cid = real_get_id(cat);
        if (cid) {
            size_t len = strlen(cid);
            if (len > 6 && strcmp(cid + len - 6, ".scope") == 0) {
                pthread_mutex_lock(&g_lock);
                if (g_home_cat_set != self) {
                    for (guint i = 0; i < g_home_cat_count; i++) {
                        free(g_home_cat_ids[i]);
                        g_home_cat_ids[i] = NULL;
                    }
                    g_home_cat_count = 0;
                    g_home_cat_set = self;
                }
                if (g_home_cat_count < MAX_HOME_CATS) {
                    g_home_cat_ids[g_home_cat_count++] = strdup(cid);
                }
                pthread_mutex_unlock(&g_lock);
            }
        }
    }

    if (real_add) {
        real_add(self, cat);
    }
}

typedef struct {
    guint32 idx;
    int rank;
    int orig;
} CatEntry;

static int cmp_cat_entry(const void *a, const void *b) {
    const CatEntry *ea = (const CatEntry *)a;
    const CatEntry *eb = (const CatEntry *)b;
    if (ea->rank != eb->rank) return (ea->rank < eb->rank) ? -1 : 1;
    return (ea->orig < eb->orig) ? -1 : 1;
}

gboolean g_dbus_connection_emit_signal(
    GDBusConnection *connection,
    const gchar *destination_bus_name,
    const gchar *object_path,
    const gchar *interface_name,
    const gchar *signal_name,
    GVariant *parameters,
    GError **error
) {
    static fn_emit_signal real_emit = NULL;
    if (!real_emit) {
        real_emit = (fn_emit_signal)dlsym(RTLD_NEXT, "g_dbus_connection_emit_signal");
    }
    if (!real_emit) return FALSE;

    if (object_path && strcmp(object_path, "/com/canonical/unity/home") == 0 &&
        interface_name && strcmp(interface_name, "com.canonical.Unity.Scope") == 0 &&
        signal_name && strcmp(signal_name, "CategoryOrderChanged") == 0 &&
        parameters && g_variant_is_of_type(parameters, G_VARIANT_TYPE("(sau)"))) {

        const gchar *chan = NULL;
        GVariantIter *iter = NULL;
        g_variant_get(parameters, "(&sau)", &chan, &iter);

        CatEntry entries[MAX_HOME_CATS];
        int n = 0;
        guint32 val = 0;

        pthread_mutex_lock(&g_lock);
        while (g_variant_iter_next(iter, "u", &val) && n < MAX_HOME_CATS) {
            entries[n].idx = val;
            entries[n].rank = priority_rank_for_index(val);
            entries[n].orig = n;
            n++;
        }
        pthread_mutex_unlock(&g_lock);
        g_variant_iter_free(iter);

        if (n > 0) {
            qsort(entries, (size_t)n, sizeof(CatEntry), cmp_cat_entry);
            GVariantBuilder b;
            g_variant_builder_init(&b, G_VARIANT_TYPE("au"));
            for (int i = 0; i < n; i++) {
                g_variant_builder_add(&b, "u", entries[i].idx);
            }
            GVariant *new_params = g_variant_new("(sau)", chan, &b);
            gboolean ok = real_emit(connection, destination_bus_name, object_path,
                                    interface_name, signal_name, new_params, error);
            if (g_variant_is_floating(parameters)) {
                g_variant_ref_sink(parameters);
                g_variant_unref(parameters);
            }
            return ok;
        }
    }

    return real_emit(connection, destination_bus_name, object_path,
                     interface_name, signal_name, parameters, error);
}

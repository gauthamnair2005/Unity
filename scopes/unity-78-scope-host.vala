using GLib;
using Unity;
using Json;

public class ScopeItem : GLib.Object {
    public string uri;
    public string title;
    public string subtitle;
    public string summary;
    public string icon;
    public string image;
    public uint category;
    public string action_label;
    public string shop_query;
    public string stream_uri;
    public string track_title;
    public string artist;
    public string album;
    public uint duration_sec;
    public string prompt;
    public string cache_file;
    public GenericArray<string> info_keys;
    public GenericArray<string> info_vals;

    public ScopeItem () {
        info_keys = new GenericArray<string> ();
        info_vals = new GenericArray<string> ();
        shop_query = "";
        stream_uri = "";
        track_title = "";
        artist = "";
        album = "";
        duration_sec = 0;
        prompt = "";
        cache_file = "";
    }
}

public class LegacyScopeHost : GLib.Object {
    private string kind;
    private string backend_path;
    private HashTable<string, ScopeItem> cache;
    private Mutex cache_mutex;

    public LegacyScopeHost (string kind, string backend_path) {
        this.kind = kind;
        this.backend_path = backend_path;
        this.cache = new HashTable<string, ScopeItem> (str_hash, str_equal);
        this.cache_mutex = Mutex ();
    }

    private string? query_via_socket (string query, string mode, GenericArray<string> filters, GLib.Cancellable? cancellable) {
        string? rt = Environment.get_user_runtime_dir ();
        if (rt == null || rt.length == 0) return null;
        string sock_path = GLib.Path.build_filename (rt, "unity-78-scopes.sock");
        if (!FileUtils.test (sock_path, FileTest.EXISTS)) return null;

        try {
            var builder = new Json.Builder ();
            builder.begin_object ();
            builder.set_member_name ("kind"); builder.add_string_value (kind);
            builder.set_member_name ("query"); builder.add_string_value (query);
            builder.set_member_name ("mode"); builder.add_string_value (mode);
            builder.set_member_name ("filters");
            builder.begin_array ();
            for (uint i = 0; i < filters.length; i++) {
                builder.add_string_value (filters[i]);
            }
            builder.end_array ();
            builder.end_object ();

            var gen = new Json.Generator ();
            gen.set_root (builder.get_root ());
            string payload = gen.to_data (null) + "\n";

            var client = new SocketClient ();
            client.set_timeout (15);
            var addr = new UnixSocketAddress (sock_path);
            var conn = client.connect (addr, cancellable);
            var out_stream = conn.get_output_stream ();
            size_t written;
            out_stream.write_all (payload.data, out written, cancellable);
            out_stream.flush (cancellable);

            var dis = new DataInputStream (conn.get_input_stream ());
            dis.set_buffer_size (65536);
            size_t len;
            string? line = dis.read_line_utf8 (out len, cancellable);
            conn.close (null);
            return line;
        } catch (Error e) {
            return null;
        }
    }

    private bool fetch_preview_detail (
        string uri,
        string title,
        out string detail_summary,
        out string detail_image,
        out GenericArray<string> detail_keys,
        out GenericArray<string> detail_vals
    ) {
        detail_summary = "";
        detail_image = "";
        detail_keys = new GenericArray<string> ();
        detail_vals = new GenericArray<string> ();
        if (uri == null || uri.length == 0) return false;
        string? rt = Environment.get_user_runtime_dir ();
        if (rt == null || rt.length == 0) return false;
        string sock_path = GLib.Path.build_filename (rt, "unity-78-scopes.sock");
        if (!FileUtils.test (sock_path, FileTest.EXISTS)) return false;

        try {
            var builder = new Json.Builder ();
            builder.begin_object ();
            builder.set_member_name ("cmd"); builder.add_string_value ("detail");
            builder.set_member_name ("kind"); builder.add_string_value (kind);
            builder.set_member_name ("uri"); builder.add_string_value (uri);
            builder.set_member_name ("title"); builder.add_string_value (title ?? "");
            builder.end_object ();

            var gen = new Json.Generator ();
            gen.set_root (builder.get_root ());
            string payload = gen.to_data (null) + "\n";

            var client = new SocketClient ();
            client.set_timeout (5);
            var conn = client.connect (new UnixSocketAddress (sock_path), null);
            size_t written;
            conn.get_output_stream ().write_all (payload.data, out written, null);
            conn.get_output_stream ().flush (null);

            var dis = new DataInputStream (conn.get_input_stream ());
            dis.set_buffer_size (65536);
            size_t len;
            string? line = dis.read_line_utf8 (out len, null);
            conn.close (null);
            if (line == null || line.strip ().length == 0) return false;

            var parser = new Json.Parser ();
            parser.load_from_data (line);
            var root = parser.get_root ();
            if (root == null || root.get_node_type () != Json.NodeType.OBJECT) return false;
            var obj = root.get_object ();
            if (obj.has_member ("summary")) {
                detail_summary = obj.get_string_member ("summary") ?? "";
            }
            if (obj.has_member ("image")) {
                detail_image = obj.get_string_member ("image") ?? "";
            }
            if (obj.has_member ("info")) {
                var arr = obj.get_array_member ("info");
                for (uint i = 0; i < arr.get_length (); i++) {
                    var pair = arr.get_array_element (i);
                    if (pair != null && pair.get_length () >= 2) {
                        detail_keys.add (pair.get_string_element (0));
                        detail_vals.add (pair.get_string_element (1));
                    }
                }
            }
            return (detail_summary.length > 0 || detail_image.length > 0 || detail_keys.length > 0);
        } catch (Error e) {
            return false;
        }
    }

    private GenericArray<ScopeItem> query_backend (string query, string mode, GenericArray<string> filters, GLib.Cancellable? cancellable) {
        var items = new GenericArray<ScopeItem> ();
        try {
            string? stdout_buf = query_via_socket (query, mode, filters, cancellable);
            if (stdout_buf == null) {
                if (cancellable != null && cancellable.is_cancelled ()) {
                    return items;
                }
                string[] argv = { "/usr/bin/python3", backend_path, kind, query, mode };
                var proc = new Subprocess.newv (argv, SubprocessFlags.STDOUT_PIPE | SubprocessFlags.STDERR_SILENCE);
                proc.communicate_utf8 (null, cancellable, out stdout_buf, null);
            }
            if (stdout_buf == null || stdout_buf.strip ().length == 0) {
                return items;
            }

            var parser = new Json.Parser ();
            parser.load_from_data (stdout_buf);
            var root = parser.get_root ();
            if (root == null || root.get_node_type () != Json.NodeType.ARRAY) {
                return items;
            }

            var arr = root.get_array ();
            uint len = arr.get_length ();
            for (uint i = 0; i < len; i++) {
                var obj = arr.get_object_element (i);
                if (obj == null) continue;
                var item = new ScopeItem ();
                item.uri = obj.has_member ("uri") ? obj.get_string_member ("uri") : "";
                item.title = obj.has_member ("title") ? obj.get_string_member ("title") : "";
                item.subtitle = obj.has_member ("subtitle") ? obj.get_string_member ("subtitle") : "";
                item.summary = obj.has_member ("summary") ? obj.get_string_member ("summary") : "";
                item.icon = obj.has_member ("icon") ? obj.get_string_member ("icon") : "applications-internet";
                item.image = obj.has_member ("image") ? obj.get_string_member ("image") : "";
                item.category = obj.has_member ("category") ? (uint) obj.get_int_member ("category") : 0;
                item.action_label = obj.has_member ("action_label") ? obj.get_string_member ("action_label") : "Open";
                item.shop_query = obj.has_member ("shop_query") ? obj.get_string_member ("shop_query") : "";
                item.stream_uri = obj.has_member ("stream_uri") ? obj.get_string_member ("stream_uri") : "";
                item.track_title = obj.has_member ("track_title") ? obj.get_string_member ("track_title") : item.title;
                item.artist = obj.has_member ("artist") ? obj.get_string_member ("artist") : "";
                item.album = obj.has_member ("album") ? obj.get_string_member ("album") : "";
                item.duration_sec = obj.has_member ("duration_sec") ? (uint) obj.get_int_member ("duration_sec") : 0;
                item.prompt = obj.has_member ("prompt") ? obj.get_string_member ("prompt") : "";
                item.cache_file = obj.has_member ("cache_file") ? obj.get_string_member ("cache_file") : "";

                if (obj.has_member ("info")) {
                    var info_arr = obj.get_array_member ("info");
                    for (uint j = 0; j < info_arr.get_length (); j++) {
                        var pair = info_arr.get_array_element (j);
                        if (pair != null && pair.get_length () >= 2) {
                            item.info_keys.add (pair.get_string_element (0));
                            item.info_vals.add (pair.get_string_element (1));
                        }
                    }
                }
                if (item.uri.length > 0 && item.title.length > 0) {
                    items.add (item);
                }
            }
        } catch (Error e) {
            warning ("LegacyScopeHost(%s) backend error: %s", kind, e.message);
        }
        return items;
    }

    public void clear_memory_cache () {
        cache_mutex.lock ();
        cache.remove_all ();
        cache_mutex.unlock ();
    }

    private GLib.Icon svg_icon (string path, string fallback) {
        if (FileUtils.test (path, FileTest.EXISTS)) {
            return new FileIcon (File.new_for_path (path));
        }
        return new ThemedIcon (fallback);
    }

    public Unity.SimpleScope build () {
        var scope = new Unity.SimpleScope ();
        var cats = new Unity.CategorySet ();
        var filters = new Unity.FilterSet ();
        string SVG_DIR = "/usr/share/icons/unity-icon-theme/places/svg/";

        if (kind == "knowledge") {
            scope.group_name = "com.canonical.Unity.Scope.Unity78.Knowledge";
            scope.unique_name = "/com/canonical/unity/scope/unity78/knowledge";
            scope.search_hint = "Search Wikipedia, people, facts, or math (wiki:, calc:)...";
            var k0 = new Unity.Category ("encyclopedia", "Knowledge & Wikipedia",
                svg_icon (SVG_DIR + "service-wikipedia.svg", "applications-internet"), Unity.CategoryRenderer.DEFAULT);
            k0.content_type = Unity.CategoryContentType.SOCIAL;
            var k1 = new Unity.Category ("sources", "Quick Facts & Calculator",
                svg_icon (SVG_DIR + "service-calculator.svg", "dialog-information"), Unity.CategoryRenderer.DEFAULT);
            k1.content_type = Unity.CategoryContentType.SOCIAL;
            cats.add (k0);
            cats.add (k1);

            var f = new Unity.CheckOptionFilter ("sources", "Sources", null, false);
            f.add_option ("wikipedia", "Wikipedia", svg_icon (SVG_DIR + "service-wikipedia.svg", "applications-internet"));
            f.add_option ("facts", "Quick Facts", svg_icon (SVG_DIR + "group-info.svg", "dialog-information"));
            f.add_option ("calc", "Calculator", svg_icon (SVG_DIR + "service-calculator.svg", "accessories-calculator"));
            filters.add (f);
        } else if (kind == "weather") {
            scope.group_name = "com.canonical.Unity.Scope.Unity78.Weather";
            scope.unique_name = "/com/canonical/unity/scope/unity78/weather";
            scope.search_hint = "Search live weather & forecast (e.g. weather:london)...";
            var wcat = new Unity.Category ("weather", "Weather & Forecast",
                svg_icon (SVG_DIR + "service-openweathermap.svg", "weather-few-clouds"), Unity.CategoryRenderer.DEFAULT);
            wcat.content_type = Unity.CategoryContentType.SOCIAL;
            cats.add (wcat);
        } else if (kind == "amazon") {
            scope.group_name = "com.canonical.Unity.Scope.Unity78.Amazon";
            scope.unique_name = "/com/canonical/unity/scope/unity78/amazon";
            scope.search_hint = "Shop Amazon products (e.g. shop:iphone)...";
            var acat = new Unity.Category ("more_suggestions", "Amazon Shopping",
                svg_icon (SVG_DIR + "service-amazon.svg", "applications-other"), Unity.CategoryRenderer.DEFAULT);
            acat.content_type = Unity.CategoryContentType.SOCIAL;
            cats.add (acat);
        } else if (kind == "books") {
            scope.group_name = "com.canonical.Unity.Scope.Unity78.Books";
            scope.unique_name = "/com/canonical/unity/scope/unity78/books";
            scope.search_hint = "Search & shop books (e.g. book:dune)...";
            cats.add (new Unity.Category ("top", "Shop Books (Apple Books & Amazon)",
                svg_icon (SVG_DIR + "group-purchase.svg", "accessories-dictionary"), Unity.CategoryRenderer.VERTICAL_TILE));
            cats.add (new Unity.Category ("recent", "Open Library Books",
                svg_icon (SVG_DIR + "group-books.svg", "accessories-dictionary"), Unity.CategoryRenderer.VERTICAL_TILE));

            var f = new Unity.CheckOptionFilter ("sources", "Book Sources", null, false);
            f.add_option ("store", "Books Store", svg_icon (SVG_DIR + "group-purchase.svg", "accessories-dictionary"));
            f.add_option ("openlib", "Open Library", svg_icon (SVG_DIR + "group-books.svg", "accessories-dictionary"));
            filters.add (f);
        } else if (kind == "music") {
            scope.group_name = "com.canonical.Unity.Scope.Unity78.Music";
            scope.unique_name = "/com/canonical/unity/scope/unity78/music";
            scope.search_hint = "Play full songs, ytm:<query>, or shop music (e.g. music:believer)...";
            var c0 = new Unity.Category ("online", "Play Full Songs",
                svg_icon (SVG_DIR + "group-songs.svg", "audio-x-generic"), Unity.CategoryRenderer.VERTICAL_TILE);
            c0.content_type = Unity.CategoryContentType.MUSIC;
            var c1 = new Unity.Category ("more", "Shop Music & Albums",
                svg_icon (SVG_DIR + "group-albums.svg", "audio-x-generic"), Unity.CategoryRenderer.VERTICAL_TILE);
            c1.content_type = Unity.CategoryContentType.MUSIC;
            var c2 = new Unity.Category ("songs", "My Music",
                svg_icon (SVG_DIR + "group-music.svg", "audio-x-generic"), Unity.CategoryRenderer.VERTICAL_TILE);
            c2.content_type = Unity.CategoryContentType.MUSIC;
            cats.add (c0);
            cats.add (c1);
            cats.add (c2);

            var f = new Unity.CheckOptionFilter ("sources", "Music Sources", null, false);
            f.add_option ("full_songs", "Full Songs", svg_icon (SVG_DIR + "group-songs.svg", "audio-x-generic"));
            f.add_option ("audius", "Audius", svg_icon (SVG_DIR + "service-soundcloud.svg", "audio-x-generic"));
            f.add_option ("store", "Music Store", svg_icon (SVG_DIR + "group-purchase.svg", "audio-x-generic"));
            f.add_option ("local", "My Music", svg_icon (SVG_DIR + "group-music.svg", "audio-x-generic"));
            f.add_option ("ytm_pip", "YouTube Music", svg_icon (SVG_DIR + "group-videos.svg", "multimedia-player"));
            filters.add (f);
        } else if (kind == "video") {
            scope.group_name = "com.canonical.Unity.Scope.Unity78.Video";
            scope.unique_name = "/com/canonical/unity/scope/unity78/video";
            scope.search_hint = "Search YouTube (yt:<query>), movies, TV, or local videos...";
            var v0 = new Unity.Category ("online", "YouTube & Online Videos",
                svg_icon (SVG_DIR + "group-videos.svg", "video-x-generic"), Unity.CategoryRenderer.VERTICAL_TILE);
            v0.content_type = Unity.CategoryContentType.VIDEO;
            var v1 = new Unity.Category ("more", "Rent & Buy Movies",
                svg_icon (SVG_DIR + "service-imdb.svg", "video-x-generic"), Unity.CategoryRenderer.VERTICAL_TILE);
            v1.content_type = Unity.CategoryContentType.VIDEO;
            var v2 = new Unity.Category ("local", "My Videos",
                svg_icon (SVG_DIR + "group-folders.svg", "video-x-generic"), Unity.CategoryRenderer.VERTICAL_TILE);
            v2.content_type = Unity.CategoryContentType.VIDEO;
            cats.add (v0);
            cats.add (v1);
            cats.add (v2);

            var f = new Unity.CheckOptionFilter ("sources", "Video Sources", null, false);
            f.add_option ("youtube", "YouTube", svg_icon (SVG_DIR + "group-videos.svg", "video-x-generic"));
            f.add_option ("movies", "Movies Store", svg_icon (SVG_DIR + "service-imdb.svg", "video-x-generic"));
            f.add_option ("tv", "TV Shows", svg_icon (SVG_DIR + "group-videos.svg", "video-x-generic"));
            f.add_option ("local", "My Videos", svg_icon (SVG_DIR + "group-folders.svg", "video-x-generic"));
            filters.add (f);
        } else if (kind == "photos") {
            scope.group_name = "com.canonical.Unity.Scope.Unity78.Photos";
            scope.unique_name = "/com/canonical/unity/scope/unity78/photos";
            scope.search_hint = "Search photos & Wikimedia Commons (e.g. photo:aurora)...";
            cats.add (new Unity.Category ("online", "Online Photos",
                svg_icon (SVG_DIR + "group-photos.svg", "image-x-generic"), Unity.CategoryRenderer.VERTICAL_TILE));
            cats.add (new Unity.Category ("mine", "My Photos",
                svg_icon (SVG_DIR + "group-folders.svg", "image-x-generic"), Unity.CategoryRenderer.VERTICAL_TILE));

            var f = new Unity.CheckOptionFilter ("sources", "Photo Sources", null, false);
            f.add_option ("wikimedia", "Wikimedia Commons", svg_icon (SVG_DIR + "group-photos.svg", "image-x-generic"));
            f.add_option ("local", "My Photos", svg_icon (SVG_DIR + "group-folders.svg", "image-x-generic"));
            filters.add (f);
        } else if (kind == "news") {
            scope.group_name = "com.canonical.Unity.Scope.Unity78.News";
            scope.unique_name = "/com/canonical/unity/scope/unity78/news";
            scope.search_hint = "Search live news & tech stories (e.g. news:ubuntu)...";
            var n0 = new Unity.Category ("top", "Top Headlines",
                svg_icon (SVG_DIR + "service-googlenews.svg", "internet-news-reader"), Unity.CategoryRenderer.DEFAULT);
            n0.content_type = Unity.CategoryContentType.SOCIAL;
            var n1 = new Unity.Category ("recent", "Tech & Hacker News",
                svg_icon (SVG_DIR + "group-news.svg", "internet-news-reader"), Unity.CategoryRenderer.DEFAULT);
            n1.content_type = Unity.CategoryContentType.SOCIAL;
            cats.add (n0);
            cats.add (n1);

            var f = new Unity.CheckOptionFilter ("sources", "News Sources", null, false);
            f.add_option ("headlines", "Top Headlines", svg_icon (SVG_DIR + "service-googlenews.svg", "internet-news-reader"));
            f.add_option ("tech", "Tech & Hacker News", svg_icon (SVG_DIR + "group-news.svg", "internet-news-reader"));
            filters.add (f);
        } else if (kind == "chat") {
            scope.group_name = "com.canonical.Unity.Scope.Unity78.Chat";
            scope.unique_name = "/com/canonical/unity/scope/unity78/chat";
            scope.search_hint = "Ask AI anything (e.g. chat:explain linux permissions)...";
            var ccat = new Unity.Category ("chat", "AI Chat (Free, No-Context)",
                svg_icon ("/opt/unity-7.8/share/unity/icons/lens-nav-gwibber.svg", "dialog-information"), Unity.CategoryRenderer.DEFAULT);
            ccat.content_type = Unity.CategoryContentType.SOCIAL;
            cats.add (ccat);

            var f = new Unity.RadioOptionFilter ("style", "Answer Style", null, false);
            f.add_option ("concise", "Concise", null);
            f.add_option ("detailed", "Detailed", null);
            f.add_option ("code", "Code / Terminal", null);
            filters.add (f);
        } else {
            scope.group_name = "com.canonical.Unity.Scope.Unity78.Recipes";
            scope.unique_name = "/com/canonical/unity/scope/unity78/recipes";
            scope.search_hint = "Search recipes & meals (e.g. recipe:pasta)...";
            var rcat = new Unity.Category ("recipes", "Recipes & Meals",
                svg_icon (SVG_DIR + "group-recipes.svg", "applications-other"), Unity.CategoryRenderer.DEFAULT);
            rcat.content_type = Unity.CategoryContentType.SOCIAL;
            cats.add (rcat);
        }

        scope.category_set = cats;
        scope.filter_set = filters;

        var schema = new Unity.Schema ();
        schema.add_field ("subtitle", "s", Unity.Schema.FieldType.OPTIONAL);
        scope.schema = schema;

        scope.set_search_func ((search) => {
            var ctx = search.search_context;
            if (ctx == null) return;
            string q = (ctx.search_query != null) ? ctx.search_query.strip () : "";
            string mode = (ctx.search_type == Unity.SearchType.GLOBAL) ? "global" : "local";

            GLib.Cancellable? gio_cancel = null;
            if (ctx.cancellable != null) {
                gio_cancel = ctx.cancellable.get_gcancellable ();
            }

            // Collect active filter option IDs from Dash Filter bar
            var active_filters = new GenericArray<string> ();
            if (ctx.filter_state != null) {
                var flist = ctx.filter_state.get_filters ();
                foreach (unowned Unity.Filter flt in flist) {
                    if (flt is Unity.OptionsFilter) {
                        var oflt = (Unity.OptionsFilter) flt;
                        foreach (unowned Unity.FilterOption opt in oflt.options) {
                            if (opt.active) {
                                active_filters.add (opt.id);
                            }
                        }
                    }
                }
            }

            var items = query_backend (q, mode, active_filters, gio_cancel);
            for (uint i = 0; i < items.length; i++) {
                if (ctx.cancellable != null && ctx.cancellable.is_cancelled ()) {
                    return;
                }
                var it = items[i];
                cache_mutex.lock ();
                cache.insert (it.uri, it);
                cache_mutex.unlock ();

                var res = Unity.ScopeResult ();
                res.uri = it.uri;
                res.icon_hint = it.icon;
                res.category = it.category;
                if (kind == "knowledge") {
                    res.result_type = Unity.ResultType.PERSONAL;
                } else if (kind == "photos") {
                    res.result_type = Unity.ResultType.PERSONAL;
                } else if (kind == "news") {
                    res.result_type = Unity.ResultType.SEMI_PERSONAL;
                } else {
                    res.result_type = Unity.ResultType.DEFAULT;
                }
                res.mimetype = "text/html";
                res.title = it.title;
                res.comment = it.subtitle;
                res.dnd_uri = it.uri;
                ctx.result_set.add_result (res);
            }
        });

        scope.set_preview_func ((previewer) => {
            var res = previewer.result;
            ScopeItem? item = null;
            cache_mutex.lock ();
            item = cache.lookup (res.uri);
            cache_mutex.unlock ();

            string title = (item != null) ? item.title : res.title;
            string subtitle = (item != null) ? item.subtitle : (res.comment ?? "");
            string summary = (item != null && item.summary.length > 0) ? item.summary : subtitle;

            // Native Unity 7 MusicPreview with built-in in-Dash Play/Pause & progress bar
            if (kind == "music" && item != null && item.stream_uri.length > 0) {
                var mpreview = new Unity.MusicPreview (
                    (item.track_title.length > 0) ? item.track_title : title,
                    (item.artist.length > 0) ? (item.artist + (item.album.length > 0 ? " — " + item.album : "")) : subtitle,
                    null
                );
                if (item.image.has_prefix ("http") || item.image.has_prefix ("/")) {
                    mpreview.image_source_uri = item.image;
                } else {
                    mpreview.image = new ThemedIcon ("audio-x-generic");
                }

                string t_title = (item.track_title.length > 0) ? item.track_title : title;
                string t_artist = (item.artist.length > 0) ? item.artist : "Unknown Artist";
                string t_album = (item.album.length > 0) ? item.album : "";
                var track = new Unity.TrackMetadata.full (
                    item.stream_uri, 1, t_title, t_artist, t_album, item.duration_sec
                );
                mpreview.add_track (track);

                // Pre-register track metadata so the Top Panel Sound Indicator shows cover art & title
                call_player_meta (item.stream_uri, t_title, t_artist, t_album, item.image, item.duration_sec);

                for (uint i = 0; i < item.info_keys.length; i++) {
                    mpreview.add_info (new Unity.InfoHint (item.info_keys[i].down (), item.info_keys[i], null, item.info_vals[i]));
                }

                mpreview.add_action (new Unity.PreviewAction ("play_bg", "Play in Background", null));
                mpreview.add_action (new Unity.PreviewAction ("yt_music", "Open on YouTube Music", null));
                mpreview.add_action (new Unity.PreviewAction ("stop_audio", "Stop", null));
                if (item.shop_query.length > 0) {
                    mpreview.add_action (new Unity.PreviewAction ("shop_amazon", "Shop on Amazon", null));
                }
                return mpreview;
            }

            // On-demand rich description hydration ONLY when clicked (never preloaded or retained)
            string hydrated_img = "";
            GenericArray<string>? hydrated_keys = null;
            GenericArray<string>? hydrated_vals = null;
            if ((kind == "knowledge" || kind == "video" || kind == "books" || kind == "news" ||
                 kind == "recipes" || kind == "weather" || kind == "photos") &&
                res.uri != null && res.uri.has_prefix ("http")) {
                string d_sum;
                string d_img;
                GenericArray<string> d_keys;
                GenericArray<string> d_vals;
                if (fetch_preview_detail (res.uri, title, out d_sum, out d_img, out d_keys, out d_vals)) {
                    if (d_sum.length > 0) {
                        summary = d_sum;
                    }
                    if (d_img.length > 0) {
                        hydrated_img = d_img;
                    }
                    if (d_keys.length > 0) {
                        hydrated_keys = d_keys;
                        hydrated_vals = d_vals;
                    }
                }
            }

            var preview = new Unity.GenericPreview (title, Markup.escape_text (summary), null);
            preview.subtitle = subtitle;

            if (hydrated_img.has_prefix ("http") || hydrated_img.has_prefix ("/")) {
                preview.image_source_uri = hydrated_img;
            } else if (item != null && (item.image.has_prefix ("http") || item.image.has_prefix ("/"))) {
                preview.image_source_uri = item.image;
            } else if (res.icon_hint != null && (res.icon_hint.has_prefix ("http") || res.icon_hint.has_prefix ("/"))) {
                preview.image_source_uri = res.icon_hint;
            } else if (res.icon_hint != null && res.icon_hint.length > 0) {
                preview.image = new ThemedIcon (res.icon_hint);
            }

            if (hydrated_keys != null && hydrated_keys.length > 0) {
                for (uint i = 0; i < hydrated_keys.length; i++) {
                    preview.add_info (new Unity.InfoHint (hydrated_keys[i].down (), hydrated_keys[i], null, hydrated_vals[i]));
                }
            } else if (item != null) {
                for (uint i = 0; i < item.info_keys.length; i++) {
                    preview.add_info (new Unity.InfoHint (item.info_keys[i].down (), item.info_keys[i], null, item.info_vals[i]));
                }
            }

            if (kind == "chat") {
                preview.add_action (new Unity.PreviewAction ("copy_answer", "Copy Answer", null));
                preview.add_action (new Unity.PreviewAction ("regen_chat", "Ask Again", null));
                preview.add_action (new Unity.PreviewAction ("websearch", "Search Web", null));
                return preview;
            }

            string act_label = (item != null && item.action_label.length > 0) ? item.action_label : "Open in Browser";
            if (kind == "video" && res.uri != null &&
                (res.uri.has_prefix ("https://www.youtube.com") || res.uri.has_prefix ("https://youtu.be"))) {
                act_label = "Watch on YouTube";
            } else if (kind == "music" && res.uri != null && res.uri.has_prefix ("https://music.youtube.com")) {
                act_label = "Open on YouTube Music";
            }
            preview.add_action (new Unity.PreviewAction ("open", act_label, null));

            if (item != null && item.shop_query.length > 0) {
                preview.add_action (new Unity.PreviewAction ("shop_amazon", "Shop on Amazon", null));
            }
            if (kind == "music" && (res.uri == null || !res.uri.has_prefix ("https://music.youtube.com"))) {
                preview.add_action (new Unity.PreviewAction ("yt_music", "Open on YouTube Music", null));
            } else if (kind == "video" && (res.uri == null || (!res.uri.has_prefix ("https://www.youtube.com") && !res.uri.has_prefix ("https://youtu.be")))) {
                preview.add_action (new Unity.PreviewAction ("yt_video", "Search on YouTube", null));
            } else if (kind == "knowledge") {
                preview.add_action (new Unity.PreviewAction ("websearch", "Search Web", null));
            }
            return preview;
        });

        scope.set_activate_func ((res, metadata, action_id) => {
            ScopeItem? item = null;
            cache_mutex.lock ();
            item = cache.lookup (res.uri);
            cache_mutex.unlock ();

            // AI Chat lens: left-click opens full Dash Preview; Preview actions copy or regenerate
            if (kind == "chat" && item != null) {
                if (action_id == "") {
                    return new Unity.ActivationResponse (Unity.HandledType.SHOW_PREVIEW, "");
                }
                if (action_id == "copy_answer") {
                    copy_text_to_clipboard (item.summary);
                    return new Unity.ActivationResponse (Unity.HandledType.HIDE_DASH, "");
                }
                if (action_id == "regen_chat") {
                    if (item.cache_file.length > 0) {
                        FileUtils.unlink (item.cache_file);
                    }
                    string p = (item.prompt.length > 0) ? item.prompt : (res.title ?? "");
                    return new Unity.ActivationResponse (Unity.HandledType.PERFORM_SEARCH, "chat:" + p);
                }
                if (action_id == "websearch") {
                    string p = (item.prompt.length > 0) ? item.prompt : (res.title ?? "");
                    string web = "https://duckduckgo.com/?q=" + Uri.escape_string (p, null, true);
                    try { AppInfo.launch_default_for_uri (web, null); } catch (Error e) {}
                    return new Unity.ActivationResponse (Unity.HandledType.HIDE_DASH, "");
                }
            }

            // Music lens: play full song directly in-Dash / background player instead of opening browser
            if (kind == "music" && item != null && item.stream_uri.length > 0) {
                if (action_id == "stop_audio") {
                    call_player_stop ();
                    return new Unity.ActivationResponse (Unity.HandledType.HIDE_DASH, "");
                }
                if (action_id == "" || action_id == "play_bg") {
                    string t_title = (item.track_title.length > 0) ? item.track_title : item.title;
                    string t_artist = (item.artist.length > 0) ? item.artist : "Unknown Artist";
                    string t_album = (item.album.length > 0) ? item.album : "";
                    call_player_background (item.stream_uri, t_title, t_artist, t_album, item.image, item.duration_sec);
                    return new Unity.ActivationResponse (Unity.HandledType.HIDE_DASH, "");
                }
            }

            string target = res.uri;
            string q_str = (item != null && item.shop_query.length > 0) ? item.shop_query : (res.title ?? "");
            if (action_id == "websearch") {
                target = "https://duckduckgo.com/?q=" + Uri.escape_string (res.title ?? "", null, true);
            } else if (action_id == "shop_amazon") {
                target = "https://www.amazon.com/s?k=" + Uri.escape_string (q_str, null, true);
            } else if (action_id == "yt_music") {
                target = "https://music.youtube.com/search?q=" + Uri.escape_string (res.title ?? "", null, true);
            } else if (action_id == "yt_video") {
                target = "https://www.youtube.com/results?search_query=" + Uri.escape_string (res.title ?? "", null, true);
            }
            try {
                AppInfo.launch_default_for_uri (target, null);
            } catch (Error e) {
                try {
                    Process.spawn_command_line_async ("xdg-open " + Shell.quote (target));
                } catch (Error e2) {
                    warning ("Failed to open URI %s: %s", target, e2.message);
                }
            }
            return new Unity.ActivationResponse (Unity.HandledType.HIDE_DASH, "");
        });

        return scope;
    }

    private void call_player_meta (string uri, string title, string artist, string album, string art_url, uint dur) {
        try {
            var bus = Bus.get_sync (BusType.SESSION);
            bus.call.begin (
                "com.canonical.Unity.Lens.Music.PreviewPlayer",
                "/com/canonical/Unity/Lens/Music/PreviewPlayer",
                "com.canonical.Unity.Lens.Music.PreviewPlayer",
                "SetTrackMeta",
                new Variant ("(sssssu)", uri, title, artist, album, art_url, dur),
                null, DBusCallFlags.NONE, 1500, null
            );
        } catch (Error e) {
            warning ("SetTrackMeta D-Bus call failed: %s", e.message);
        }
    }

    private void call_player_background (string uri, string title, string artist, string album, string art_url, uint dur) {
        try {
            var bus = Bus.get_sync (BusType.SESSION);
            bus.call.begin (
                "com.canonical.Unity.Lens.Music.PreviewPlayer",
                "/com/canonical/Unity/Lens/Music/PreviewPlayer",
                "com.canonical.Unity.Lens.Music.PreviewPlayer",
                "PlayBackground",
                new Variant ("(sssssu)", uri, title, artist, album, art_url, dur),
                null, DBusCallFlags.NONE, 1500, null
            );
        } catch (Error e) {
            warning ("PlayBackground D-Bus call failed: %s", e.message);
        }
    }

    private void copy_text_to_clipboard (string text) {
        try {
            string[] argv = {
                "/usr/bin/python3", "-c",
                "import sys, gi; gi.require_version('Gtk','3.0'); from gi.repository import Gtk, Gdk, GLib; " +
                "cb = Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD); cb.set_text(sys.argv[1], -1); cb.store(); " +
                "GLib.timeout_add(300, Gtk.main_quit); Gtk.main()",
                text
            };
            new Subprocess.newv (argv, SubprocessFlags.STDOUT_SILENCE | SubprocessFlags.STDERR_SILENCE);
            string[] notify_argv = { "notify-send", "-i", "dialog-information", "Unity AI Chat", "Answer copied to clipboard." };
            new Subprocess.newv (notify_argv, SubprocessFlags.STDOUT_SILENCE | SubprocessFlags.STDERR_SILENCE);
        } catch (Error e) {
            warning ("Clipboard copy failed: %s", e.message);
        }
    }

    private void call_player_stop () {
        try {
            var bus = Bus.get_sync (BusType.SESSION);
            bus.call.begin (
                "com.canonical.Unity.Lens.Music.PreviewPlayer",
                "/com/canonical/Unity/Lens/Music/PreviewPlayer",
                "com.canonical.Unity.Lens.Music.PreviewPlayer",
                "StopAll",
                null,
                null, DBusCallFlags.NONE, 1500, null
            );
        } catch (Error e) {
            warning ("StopAll D-Bus call failed: %s", e.message);
        }
    }
}

int main (string[] args) {
    if (args.length < 2) {
        stderr.printf ("Usage: %s <kind> [backend_path]\n", args[0]);
        return 1;
    }
    string kind = args[1];
    string backend = "/opt/unity-7.8/libexec/unity-78-scope-backend.py";
    if (args.length >= 3) {
        backend = args[2];
    }

    var host = new LegacyScopeHost (kind, backend);
    var scope = host.build ();
    var connector = new Unity.ScopeDBusConnector (scope);
    try {
        connector.export ();
    } catch (Error e) {
        stderr.printf ("Failed to export Unity scope '%s': %s\n", kind, e.message);
        return 1;
    }

    Unix.signal_add (ProcessSignal.INT, () => { Unity.ScopeDBusConnector.quit (); return false; });
    Unix.signal_add (ProcessSignal.TERM, () => { Unity.ScopeDBusConnector.quit (); return false; });
    Unix.signal_add (ProcessSignal.USR1, () => { host.clear_memory_cache (); return true; });

    Unity.ScopeDBusConnector.run ();
    return 0;
}

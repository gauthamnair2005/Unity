cappletname = online-accounts

SUBDIRS = icons

INCLUDES =						\
	$(PANEL_CFLAGS)					\
	$(ONLINE_ACCOUNTS_CFLAGS)			\
	-DGNOMECC_DATA_DIR="\"$(pkgdatadir)\""		\
	-DGNOMELOCALEDIR="\"$(datadir)/locale\""	\
	$(NULL)

ccpanelsdir = $(PANELS_DIR)
ccpanels_LTLIBRARIES = libonline-accounts.la

libonline_accounts_la_SOURCES =		\
	online-accounts-module.c	\
	cc-online-accounts-panel.c	\
	cc-online-accounts-panel.h

libonline_accounts_la_LIBADD = $(PANEL_LIBS) $(ONLINE_ACCOUNTS_LIBS)
libonline_accounts_la_LDFLAGS = $(PANEL_LDFLAGS)

@INTLTOOL_DESKTOP_RULE@

desktopdir = $(datadir)/applications
desktop_in_files = unity-online-accounts-panel.desktop.in
desktop_DATA = $(desktop_in_files:.desktop.in=.desktop)

CLEANFILES = $(desktop_in_files) $(desktop_DATA)

-include $(top_srcdir)/git.mk

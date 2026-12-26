// Only the ordinary account on the disposable offline test machine can use
// this fixture. Hold one open key. Never accept a path or ACL from a caller.
using System;
using System.ComponentModel;
using System.IO;
using System.Runtime.InteropServices;
using System.Security.AccessControl;
using System.Security.Principal;
using Microsoft.Win32;
using Microsoft.Win32.SafeHandles;

namespace Lexift.Coexist
{
    public sealed class GuestStartupDenial : IDisposable
    {
        [DllImport("advapi32.dll")]
        static extern int RegSetKeySecurity(SafeRegistryHandle key, uint sections, byte[] descriptor);

        const string Run = @"Software\Microsoft\Windows\CurrentVersion\Run";
        const AccessControlSections Access = AccessControlSections.Access;
        readonly RegistryKey key;
        readonly string before;
        readonly byte[] saved;
        bool restoring;

        GuestStartupDenial(RegistryKey key, RegistrySecurity permissions)
        {
            this.key = key;
            before = permissions.GetSecurityDescriptorSddlForm(Access);
            saved = permissions.GetSecurityDescriptorBinaryForm();
        }

        static void Write(RegistryKey key, byte[] descriptor)
        {
            // DACL_SECURITY_INFORMATION only. In particular, do not request
            // propagation or alter owner, group, or audit information.
            int result = RegSetKeySecurity(key.Handle, 4, descriptor);
            if (result != 0) throw new Win32Exception(result);
        }

        static void CheckWriter(RegistryKey hive, bool allowed)
        {
            try
            {
                using var candidate = hive.OpenSubKey(Run, RegistryKeyPermissionCheck.ReadWriteSubTree,
                    RegistryRights.SetValue);
                if (candidate == null || !allowed) throw new InvalidOperationException("unexpected writer access");
            }
            catch (Exception e) when (!allowed &&
                (e is UnauthorizedAccessException || e is System.Security.SecurityException))
            {
                // Access denied. The actual UI must also fail and show the error.
            }
        }

        public static GuestStartupDenial Begin(string run)
        {
            if (!System.Text.RegularExpressions.Regex.IsMatch(run, @"\A[0-9a-f]{10}\z") ||
                !Environment.MachineName.Equals("LX" + run, StringComparison.OrdinalIgnoreCase) ||
                Environment.UserName != "LxGuest-" + run || !Environment.UserInteractive ||
                !Environment.Is64BitProcess)
                throw new InvalidOperationException("wrong synthetic account");
            using var identity = WindowsIdentity.GetCurrent();
            var principal = new WindowsPrincipal(identity);
            if (identity.User == null || principal.IsInRole(WindowsBuiltInRole.Administrator))
                throw new InvalidOperationException("ordinary user required");

            using var hive = RegistryKey.OpenBaseKey(RegistryHive.CurrentUser, RegistryView.Registry64);
            CheckWriter(hive, true);
            var key = hive.OpenSubKey(Run, RegistryKeyPermissionCheck.ReadWriteSubTree,
                RegistryRights.ReadPermissions | RegistryRights.ChangePermissions | RegistryRights.QueryValues)
                ?? throw new InvalidOperationException("no Run key");
            GuestStartupDenial lease = null;
            try
            {
                string id = String.Concat(run, run, run, run).Substring(0, 32);
                string file = Path.Combine(Lexift.Installation.Native.MoveFixture(id, false), "lexift-next.exe");
                if (key.GetValueKind("LexiftNext") != RegistryValueKind.String ||
                    key.GetValue("LexiftNext") as string != "\"" + file + "\" --background")
                    throw new InvalidOperationException("wrong test command");
                var acl = key.GetAccessControl(Access);
                if (!acl.AreAccessRulesCanonical) throw new InvalidOperationException("noncanonical permissions");
                lease = new GuestStartupDenial(key, acl);
                acl.AddAccessRule(new RegistryAccessRule(identity.User, RegistryRights.SetValue, AccessControlType.Deny));
                Write(key, acl.GetSecurityDescriptorBinaryForm());
                lease.restoring = true;
                CheckWriter(hive, false);
                return lease;
            }
            catch
            {
                if (lease?.restoring == true) lease.Dispose();
                else key.Dispose();
                throw;
            }
        }

        public void Dispose()
        {
            if (!restoring) return;
            restoring = false;
            using (key)
            {
                Write(key, saved);
                var after = key.GetAccessControl(Access);
                if (after.GetSecurityDescriptorSddlForm(Access) != before)
                    throw new InvalidOperationException("startup permissions changed");
            }
            using var hive = RegistryKey.OpenBaseKey(RegistryHive.CurrentUser, RegistryView.Registry64);
            CheckWriter(hive, true);
        }
    }
}

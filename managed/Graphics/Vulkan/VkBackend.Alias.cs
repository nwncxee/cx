using System;
using System.Collections.Generic;
using CX.Rhi;
using Vortice.Vulkan;

namespace CX.Graphics.Rhi;

/// <summary>
/// Alias groups: images naming one <see cref="ImageDesc.Alias"/> share one VMA allocation, with ownership,
/// liveness fault detection, and <c>Behind</c> retirement backed by the Verus-verified Rust core (<c>cxrs</c>).
/// </summary>
internal sealed unsafe partial class VkBackend
{
    /// <summary>One group's allocation and the images bound to it.</summary>
    private sealed class AliasGroup(string name)
    {
        public readonly string Name = name;
        public readonly List<VkImg> Members = new();
        public readonly IntPtr State = cxrs_vk_alias_new();
        public VmaAllocation Alloc => new((nint)cxrs_vk_alias_alloc(State));
        public ulong Size => cxrs_vk_alias_size(State);
        public uint TypeBits => cxrs_vk_alias_type_bits(State);
        public uint Owner => cxrs_vk_alias_owner(State);
        public bool Shrink => cxrs_vk_alias_shrink(State) != 0;
        public uint BehindCount => cxrs_vk_alias_behind_count(State);
        public bool MoveBack
        {
            get => cxrs_vk_alias_move_back(State) != 0;
            set => cxrs_vk_alias_set_move_back(State, (byte)(value ? 1 : 0));
        }
    }

    private readonly Dictionary<string, AliasGroup> _alias = new();
    /// <summary>A frame ended, so the next graphics submit moves the groups that lost a member.</summary>
    private bool _shrinkDue;

    /// <summary>A group member of <paramref name="d"/>: a fresh image bound into its group's allocation.</summary>
    private ImageId CreateAliased(in ImageDesc d, string group)
    {
        if ((d.Use & ImageUse.Async) != 0)
            return Refused<ImageId>($"image {d.Label}: alias group {group} takes no async image -- the queues would order the shared memory apart");
        if (!_alias.TryGetValue(group, out AliasGroup? g)) _alias[group] = g = new AliasGroup(group);
        ImageId id = Attach(d, g);
        if (id.IsNull && g.Members.Count == 0) { _alias.Remove(group); cxrs_vk_alias_free(g.State); }
        return id;
    }

    /// <summary>A fresh image for <paramref name="d"/> bound into <paramref name="g"/>'s allocation.</summary>
    private ImageId Attach(in ImageDesc d, AliasGroup g)
    {
        var img = new VkImg { Desc = d, Group = g };
        if (!MakeUnbound(img))
            return Refused<ImageId>($"image {d.Label}: vkCreateImage refused {d.Kind} {d.Fmt} {d.W}x{d.H}");
        VkMemoryRequirements req;
        _vkd.vkGetImageMemoryRequirements(img.Image, &req);
        NativeAttachCheck chk;
        cxrs_vk_alias_attach_check(g.State, req.size, req.alignment, req.memoryTypeBits, &chk);
        if (chk.NoSharedType != 0)
        {
            _vkd.vkDestroyImage(img.Image);
            return Refused<ImageId>($"image {d.Label} shares no memory type with alias group {g.Name}'s members -- "
                                  + $"give it a lane of its own, or no alias at all");
        }
        img.AliasMemberId = cxrs_vk_alias_add_member(g.State);
        g.Members.Add(img);
        if (!(chk.Fits != 0 ? BindInto(img, g) : Rehome(g, chk.NeedSize, chk.Bits, img)))
        {
            g.Members.Remove(img);
            cxrs_vk_alias_remove_member(g.State, img.AliasMemberId);
            img.AliasMemberId = 0;
            if (img.Image.IsNotNull) _vkd.vkDestroyImage(img.Image);
            return Refused<ImageId>($"image {d.Label}: alias group {g.Name} could not take it at {chk.NeedSize} bytes");
        }
        if (img.Group == null)
            return Refused<ImageId>($"image {d.Label}: alias group {g.Name} dropped it rebinding its members (logged above)");
        Name(VkObjectType.Image, img.Image.Handle, d.Label);
        return new ImageId(_images.Add(img));
    }

    /// <summary>A VkImage for <paramref name="img"/>'s desc, no memory bound yet.</summary>
    private bool MakeUnbound(VkImg img)
    {
        VkImageCreateInfo ici = ImageInfo(img.Desc, null);
        VkImage image;
        if (_vkd.vkCreateImage(&ici, &image) != VkResult.Success) return false;
        img.Image = image;
        return true;
    }

    /// <summary>Bind <paramref name="img"/> at offset 0 of its group's allocation and make its view.</summary>
    private bool BindInto(VkImg img, AliasGroup g)
    {
        VmaAllocation alloc = g.Alloc;
        if (Vma.vmaBindImageMemory(_vma, alloc, img.Image) != VkResult.Success) return false;
        img.View = View(img.Image, img.Desc, -1);
        img.Home = alloc;
        img.Layout = VkImageLayout.Undefined;
        img.Written = false;
        img.BarBatch = -1;
        cxrs_vk_alias_bind_member(g.State, img.AliasMemberId);
        return true;
    }

    /// <summary>A new allocation of <paramref name="size"/> bytes for <paramref name="g"/>, remaking members as needed.</summary>
    private bool Rehome(AliasGroup g, ulong size, uint bits, VkImg? fresh, bool deviceOnly = false)
    {
        var req = new VkMemoryRequirements { size = size, alignment = 1, memoryTypeBits = bits };
        foreach (VkImg m in g.Members)
        {
            VkMemoryRequirements mr;
            _vkd.vkGetImageMemoryRequirements(m.Image, &mr);
            req.alignment = Math.Max(req.alignment, mr.alignment);
        }
        var aci = new VmaAllocationCreateInfo { requiredFlags = VkMemoryPropertyFlags.DeviceLocal, flags = VmaAllocationCreateFlags.DedicatedMemory, priority = HighPriority };
        VkResult r;
        VmaAllocation a;
        while (EvictedFor(r = Vma.vmaAllocateMemory(_vma, &req, &aci, out a, out _), (long)size)) { }
        if (r != VkResult.Success && (deviceOnly || !NoRoom(r))) return false;
        if (r != VkResult.Success)
        {
            aci.requiredFlags = 0;
            if (Vma.vmaAllocateMemory(_vma, &req, &aci, out a, out _) != VkResult.Success) return false;
            _groupsSpilled |= OffDevice(a);
        }
        Vma.vmaSetAllocationName(_vma, a, "alias " + g.Name);
        cxrs_vk_alias_rehome_install(g.State, (ulong)a.Handle, size, req.alignment, bits);
        uint freshId = fresh?.AliasMemberId ?? 0u;
        for (int i = g.Members.Count - 1; i >= 0; i--)
        {
            VkImg m = g.Members[i];
            if (cxrs_vk_alias_rehome_should_skip(g.State, m.AliasMemberId, freshId) != 0) continue;
            if (m != fresh)
            {
                VkImage was = m.Image;
                VkImageView view = m.View;
                VkImageView[]? mips = m.MipViews, layers = m.LayerViews;
                InvalidateImageViews(view, mips, layers);
                LaterThanBindless(() => { FreeViews(view, mips, layers); _vkd.vkDestroyImage(was); });
                m.MipViews = null; m.LayerViews = null; m.Image = default; m.View = default;
                if (!MakeUnbound(m)) { Orphan(g, i, "could not be remade"); continue; }
            }
            if (!BindInto(m, g)) Orphan(g, i, "could not be bound");
        }
        cxrs_vk_alias_rehome_finish(g.State);
        DrainAliasFreed(g);
        return true;
    }

    /// <summary>Queue every unreferenced <c>Behind</c> allocation Rust drained from <paramref name="g"/> for deferred free.</summary>
    private void DrainAliasFreed(AliasGroup g)
    {
        ulong raw;
        while (cxrs_vk_alias_pop_freed(g.State, &raw) != 0)
        {
            var alloc = new VmaAllocation((nint)raw);
            LaterThanBindless(() => Vma.vmaFreeMemory(_vma, alloc));
        }
    }

    /// <summary>The member at <paramref name="at"/> leaves <paramref name="g"/> with no image and no view, loudly.</summary>
    private void Orphan(AliasGroup g, int at, string why)
    {
        VkImg m = g.Members[at];
        g.Members.RemoveAt(at);
        cxrs_vk_alias_remove_member(g.State, m.AliasMemberId);
        m.AliasMemberId = 0;
        if (m.Image.IsNotNull) _vkd.vkDestroyImage(m.Image);
        m.Group = null;
        m.Home = default;
        m.Image = default; m.View = default; m.MipViews = null; m.LayerViews = null;
        Fault($"alias group {g.Name}: {m.Desc.Label} {why} -- it is out of the group, and every use of it is refused");
    }

    /// <summary>An image's views; the image and its memory are left alone.</summary>
    private void FreeViews(VkImageView view, VkImageView[]? mips, VkImageView[]? layers)
    {
        if (view.IsNotNull) _vkd.vkDestroyImageView(view);
        if (mips != null) foreach (VkImageView v in mips) if (v.IsNotNull) _vkd.vkDestroyImageView(v);
        if (layers != null) foreach (VkImageView v in layers) if (v.IsNotNull) _vkd.vkDestroyImageView(v);
    }

    /// <summary>A member destroyed: the group's memory goes with its last member.</summary>
    private void Leave(VkImg img)
    {
        AliasGroup g = img.Group!;
        g.Members.Remove(img);
        byte empty = cxrs_vk_alias_leave_member(g.State, img.AliasMemberId);
        img.AliasMemberId = 0;
        DrainAliasFreed(g);
        if (empty == 0) return;
        _alias.Remove(g.Name);
        cxrs_vk_alias_free(g.State);
    }

    /// <summary>One frame's use of the lanes is over: no member holds contents into the next frame.</summary>
    internal void EndAliasFrame()
    {
        _shrinkDue = true;
        foreach (AliasGroup g in _alias.Values) cxrs_vk_alias_end_frame(g.State);
    }

    /// <summary>Groups that lost a member or left members behind move onto an allocation the rest need.</summary>
    private void ShrinkGroups()
    {
        if (!_shrinkDue) return;
        _shrinkDue = false;
        foreach (AliasGroup g in _alias.Values)
        {
            bool back = g.MoveBack;
            g.MoveBack = false;
            if (!g.Shrink && g.BehindCount == 0 && !back) continue;
            cxrs_vk_alias_clear_shrink(g.State);
            ulong need = 0;
            foreach (VkImg m in g.Members)
            {
                VkMemoryRequirements r;
                _vkd.vkGetImageMemoryRequirements(m.Image, &r);
                need = Math.Max(need, r.size);
            }
            if ((need < g.Size || g.BehindCount > 0 || back) && !Rehome(g, need, g.TypeBits, null, deviceOnly: back) && !back)
                Fault($"alias group {g.Name}: moving onto {need} bytes was refused");
        }
    }

    /// <summary>Make <paramref name="img"/> its group's owner, reporting any simultaneous-liveness hazard.</summary>
    private bool Claim(VkImg img, VkImageLayout to, bool writes)
    {
        AliasGroup? g = img.Group;
        if (g == null) return false;
        NativeClaimResult res;
        cxrs_vk_alias_claim(g.State, img.AliasMemberId, (uint)to, (byte)(writes ? 1 : 0), &res);
        if (res.Claimed == 0) return false;
        if (res.Fault == ClaimFaultReadAfterLost)
            LaneFault(g, img, "is read after its memory went to", MemberById(g, res.PrevOwner));
        else if (res.Fault == ClaimFaultDiscardUnread)
            LaneFault(g, img, "discards the unread write of", MemberById(g, res.PrevOwner));
        img.Layout = VkImageLayout.Undefined;
        img.Written = false;
        return true;
    }

    private static VkImg? MemberById(AliasGroup g, uint memberId)
    {
        if (memberId == 0) return null;
        foreach (VkImg m in g.Members) if (m.AliasMemberId == memberId) return m;
        return null;
    }

    /// <summary>Two members of <paramref name="g"/> live at once, counted always and worded while refusals still log.</summary>
    private void LaneFault(AliasGroup g, VkImg img, string what, VkImg? other)
    {
        if (!Logging) { Fault(); return; }
        Fault($"alias group {g.Name}: {img.Desc.Label} {what} {other?.Desc.Label ?? "a move of the group's memory"}"
            + " -- the two are live at once");
    }
}
